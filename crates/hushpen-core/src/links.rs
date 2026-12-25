//! The project pages About opens, each named once. The update feed keeps its own address in the
//! app's `net/update.rs`.

/// The project website.
pub const SITE_URL: &str = "https://hushpen.samhq.app/";

/// The benchmark numbers behind the Models dots, and how they were measured.
pub const BENCHMARKS_URL: &str = "https://hushpen.samhq.app/benchmarks";

/// The repository.
pub const REPO_URL: &str = "https://github.com/samhqapp/hushpen";

/// The SamHQ forum for questions and feedback.
pub const FORUM_URL: &str = "https://forum.samhq.app/";

/// The SamHQ support mailbox.
pub const SUPPORT_URL: &str = "mailto:support@samhq.app";

/// Where a Hugging Face account makes the access token for a model with terms to accept.
pub const HUGGING_FACE_TOKENS_URL: &str = "https://huggingface.co/settings/tokens";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_project_urls_are_these_constants() {
        assert_eq!(SITE_URL, "https://hushpen.samhq.app/");
        assert_eq!(REPO_URL, "https://github.com/samhqapp/hushpen");
        assert_eq!(FORUM_URL, "https://forum.samhq.app/");
        assert_eq!(SUPPORT_URL, "mailto:support@samhq.app");
        assert_eq!(BENCHMARKS_URL, format!("{SITE_URL}benchmarks"));
    }
}
