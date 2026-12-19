//! Visibility gates for periodic work that should sleep when nothing is on screen.

/// Full Git snapshot poll only while the right sidebar is showing.
pub fn should_poll_git_snapshot(right_sidebar_visible: bool) -> bool {
    right_sidebar_visible
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn visibility_helpers_skip_hidden_surfaces() {
        assert!(!should_poll_git_snapshot(false));
        assert!(should_poll_git_snapshot(true));
    }
}
