package hushpen;

import java.util.function.Supplier;
import java.util.regex.Matcher;
import java.util.regex.Pattern;
import org.tomlj.Toml;
import org.tomlj.TomlParseResult;

public record AndroidVersion(String name, int code) {
    private static final Pattern FORMAT = Pattern.compile(
        "(0|[1-9][0-9]{0,2})[.](0|[1-9][0-9]?)[.](0|[1-9][0-9]?)(?:-(alpha|beta|rc)[.](0|[1-9][0-9]?))?");
    private static final String ALLOWED =
        "MAJOR.MINOR.PATCH with an optional -alpha.N, -beta.N or -rc.N, major 0-499, other numbers 0-99, no leading zeros";
    private static final long MAX_MAJOR = 499;
    private static final long MAX_CODE = 2_100_000_000L;

    public static AndroidVersion parse(String version) {
        return parse(version, "The Android version");
    }

    public static AndroidVersion resolve(String override, Supplier<String> cargoToml) {
        if (override != null && !override.isBlank()) return parse(override, "HUSHPEN_BUILD_VERSION");
        TomlParseResult toml = Toml.parse(cargoToml.get());
        if (toml.hasErrors()) {
            throw new IllegalArgumentException(
                "Cargo.toml is not valid TOML: " + toml.errors().get(0)
                    + ". Expected workspace.package.version as " + ALLOWED + ".");
        }
        Object version;
        try {
            version = toml.get("workspace.package.version");
        } catch (RuntimeException error) {
            throw new IllegalArgumentException(
                "Cargo.toml workspace.package.version could not be read. Expected " + ALLOWED + ".", error);
        }
        if (!(version instanceof String text)) {
            throw new IllegalArgumentException(
                "Cargo.toml workspace.package.version must be a string, found " + version + ". Expected " + ALLOWED + ".");
        }
        return parse(text, "Cargo.toml workspace.package.version");
    }

    private static AndroidVersion parse(String version, String source) {
        Matcher match = version == null ? null : FORMAT.matcher(version);
        if (match == null || !match.matches()) throw invalid(version, source);
        long major = Long.parseLong(match.group(1));
        if (major > MAX_MAJOR) throw invalid(version, source);
        long base = (major * 100L + Long.parseLong(match.group(2))) * 100L + Long.parseLong(match.group(3));
        long code = 2L + base * 400L + slot(match.group(4), match.group(5));
        if (code < 2 || code > MAX_CODE) throw invalid(version, source);
        return new AndroidVersion(version, Math.toIntExact(code));
    }

    private static long slot(String channel, String number) {
        if (channel == null) return 300;
        long value = Long.parseLong(number);
        return switch (channel) {
            case "alpha" -> value;
            case "beta" -> 100 + value;
            default -> 200 + value;
        };
    }

    private static IllegalArgumentException invalid(String version, String source) {
        return new IllegalArgumentException(source + " is invalid: \"" + version + "\". Expected " + ALLOWED + ".");
    }
}
