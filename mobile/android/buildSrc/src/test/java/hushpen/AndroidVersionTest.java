package hushpen;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertThrows;
import static org.junit.Assert.assertTrue;

import java.util.List;
import java.util.function.Supplier;
import org.junit.Test;

public class AndroidVersionTest {
    private static final String CARGO = String.join("\n",
        "# version = \"9.9.9\"",
        "[workspace]",
        "members = [\"a\"]",
        "[workspace.package]",
        "version = \"2.7.2\"",
        "[workspace.dependencies]",
        "serde = { version = \"1.0.200\" }",
        "[package]",
        "version = \"8.8.8\"");
    private static final Supplier<String> UNREAD = () -> {
        throw new AssertionError("Cargo.toml must not be read.");
    };

    @Test
    public void releasesGetTheirExactCodesInOrder() {
        List<AndroidVersion> expected = List.of(
            new AndroidVersion("2.7.0-alpha.2", 8280004),
            new AndroidVersion("2.7.2", 8281102),
            new AndroidVersion("2.7.3-alpha.1", 8281203),
            new AndroidVersion("2.7.3-alpha.2", 8281204),
            new AndroidVersion("2.7.3-beta.1", 8281303),
            new AndroidVersion("2.7.3-rc.1", 8281403),
            new AndroidVersion("2.7.3", 8281502));
        int previous = 1;
        for (AndroidVersion version : expected) {
            assertEquals(version, AndroidVersion.parse(version.name()));
            assertEquals(AndroidVersion.parse(version.name()), AndroidVersion.parse(version.name()));
            assertTrue(version.name(), version.code() > previous);
            previous = version.code();
        }
    }

    @Test
    public void channelsAndCarriesNeverOverlap() {
        assertOlder("2.7.3-alpha.9", "2.7.3-alpha.10");
        assertOlder("2.7.3-alpha.99", "2.7.3-beta.0");
        assertOlder("2.7.3-beta.99", "2.7.3-rc.0");
        assertOlder("2.7.3-rc.99", "2.7.3");
        assertOlder("2.7.3", "2.7.4-alpha.0");
        assertOlder("2.7.99", "2.8.0-alpha.0");
        assertOlder("2.99.99", "3.0.0-alpha.0");
    }

    @Test
    public void extremesFitTheAndroidLimit() {
        assertEquals(2, AndroidVersion.parse("0.0.0-alpha.0").code());
        assertEquals(1999999902, AndroidVersion.parse("499.99.99").code());
    }

    @Test
    public void otherShapesAreRejected() {
        List<String> versions = List.of(
            "500.0.0", "999.0.0", "1.100.0", "1.0.100", "1.0.0-rc.100", "99999999999999999999.0.0",
            "1.0.0-alpha.99999999999999999999", "02.7.3", "2.07.3", "2.7.03", "2.7", "2", "2.7.3.1", "v2.7.3",
            "2.7.3-alpha", "2.7.3-alpha.", "2.7.3-alpha.01", "2.7.3-beta.-1", "2.7.3-dev", "2.7.3-preview.1",
            "2.7.3-Alpha.1", "2.7.3+build.1", "2.7.3-alpha.1+build.1", "+2.7.3", "-2.7.3", "2.7.3x", "2..3",
            "٢.7.3", " 2.7.3", "2.7.3 ", "2.7.3\n", "2.7.3-alpha.1\t", "", " ");
        for (String version : versions) {
            IllegalArgumentException error =
                assertThrows(version, IllegalArgumentException.class, () -> AndroidVersion.parse(version));
            assertTrue(error.getMessage(), error.getMessage().contains("0-499"));
        }
        assertThrows(IllegalArgumentException.class, () -> AndroidVersion.parse(null));
    }

    @Test
    public void blankOverridesUseTheWorkspaceVersion() {
        AndroidVersion expected = new AndroidVersion("2.7.2", 8281102);
        assertEquals(expected, AndroidVersion.resolve(null, () -> CARGO));
        assertEquals(expected, AndroidVersion.resolve("", () -> CARGO));
        assertEquals(expected, AndroidVersion.resolve(" \t\n", () -> CARGO));
    }

    @Test
    public void overridesNeverReadOrFallBackToCargo() {
        assertEquals(new AndroidVersion("2.7.3-alpha.1", 8281203), AndroidVersion.resolve("2.7.3-alpha.1", UNREAD));
        for (String override : List.of("2.7.3-dev", " 2.7.3", "2.7.3 ", "v2.7.3")) {
            IllegalArgumentException error =
                assertThrows(IllegalArgumentException.class, () -> AndroidVersion.resolve(override, UNREAD));
            assertTrue(error.getMessage(), error.getMessage().contains("HUSHPEN_BUILD_VERSION"));
        }
    }

    @Test
    public void badManifestsFail() {
        List<String> manifests = List.of(
            "",
            "[package]\nversion = \"2.7.2\"",
            "[workspace]\nmembers = []",
            "[workspace.package]\nedition = \"2024\"",
            "[workspace.package]\nversion = \"2.7.2\"\nversion = \"2.7.3\"",
            "[workspace.package\nversion = \"2.7.2\"",
            "[workspace.package]\nversion = 2.7",
            "[workspace.package]\nversion = 2",
            "[workspace.package]\nversion = \"\"",
            "[workspace.package]\nversion = \" 2.7.2\"",
            "[workspace.package]\nversion = \"2.7.2-dev\"",
            "[workspace]\npackage = \"2.7.2\"");
        for (String manifest : manifests) {
            IllegalArgumentException error =
                assertThrows(manifest, IllegalArgumentException.class, () -> AndroidVersion.resolve(null, () -> manifest));
            assertTrue(error.getMessage(), error.getMessage().contains("Cargo.toml"));
            assertTrue(error.getMessage(), error.getMessage().contains("MAJOR.MINOR.PATCH"));
            assertTrue(error.getMessage(), error.getMessage().contains("major 0-499, other numbers 0-99"));
        }
    }

    private static void assertOlder(String older, String newer) {
        assertTrue(older + " < " + newer, AndroidVersion.parse(older).code() < AndroidVersion.parse(newer).code());
    }
}
