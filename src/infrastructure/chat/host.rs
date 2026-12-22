//! Scope the host identity to this headless provider invocation. A user can
//! start Vibra from another terminal and share an AGENTS.md across both.
use crate::domain::chat::{ChatAccess, ChatAgent, visualize};
use std::process::Command;

const PANE_VARS: &[&str] = &[
    "REX_BLOCK",
    "REX_SERVER",
    "REX_BIN_DIR",
    "TERM_PROGRAM_VERSION",
    "VIBRA_PANE_ID",
    "VIBRA_AUTOMATION_TOKEN",
    "VIBRA_AUTOMATION_SOCKET",
];

pub(super) fn configure(command: &mut Command) {
    for key in PANE_VARS {
        command.env_remove(key);
    }
    command.env("TERM_PROGRAM", "Vibra").env("VIBRA_CHAT", "1");
}

pub(super) fn launch_script(args: &[&str]) -> String {
    // Login profiles can re-export terminal variables. Reset them on both
    // sides of the profile, without changing the user's PATH or shell files.
    format!(
        r#"cd "$VIBRA_CHAT_DIRECTORY" || exit 1; unset {}; export TERM_PROGRAM=Vibra VIBRA_CHAT=1; exec {}"#,
        PANE_VARS.join(" "),
        args.join(" ")
    )
}

// The headless client has different output options. Terminal sessions
// identify their own host through the optional Codex activity hook instead.
const CONTEXT: &str = r#"<vibra_chat>
This is Vibra's native chat, outside Rex. @Artifact requests an interactive HTML canvas in a new tab next to this chat. Use the Visualize format for artifacts, including each complete revised version. When asked for an in-conversation visual, use Codex Visualize. Prefer self-contained HTML fragments with local controls. Do not run rexweb, start a server or write display files to the project for inline visuals."#;

pub(super) fn message(agent: ChatAgent, access: ChatAccess, prompt: &str) -> String {
    if agent != ChatAgent::Codex {
        return prompt.to_owned();
    }
    let mut context = CONTEXT.to_owned();
    if visualize::request(prompt).is_some() {
        context.push_str(
            "\n@Artifact, @Visualize or $visualize explicitly requests the Visualize skill. ",
        );
        if let Some(path) = super::visualize::skill_path()
            && let Some(path) = path.to_str().filter(|p| !p.chars().any(char::is_control))
        {
            context.push_str(&format!(
                "Consult the installed Visualize skill at {path:?} for fragment authoring. "
            ));
        }
    }
    match access {
        ChatAccess::ReadOnly => context.push_str("\nThis chat is read-only. For Visualize, deliver the HTML fragment in the final answer inside a fenced code block labeled visualize (visualize-wide for wide mode) in place of the file and path reference. Do not request write access."),
        ChatAccess::Edit => context.push_str("\nFor Visualize, use the standard content reference and the visualization directory granted to this Codex thread. If none is granted, deliver the HTML fragment in the final answer inside a fenced code block labeled visualize (visualize-wide for wide mode). Do not use other paths."),
    }
    format!("{context}\n</vibra_chat>\n\n{prompt}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codex_visualize_context_never_goes_to_other_agents() {
        let prompt = "@Visualize a diagram\n$visualize";
        for access in [ChatAccess::ReadOnly, ChatAccess::Edit] {
            for agent in [ChatAgent::Claude, ChatAgent::Gemini] {
                assert_eq!(message(agent, access, prompt), prompt);
            }
            let input = message(ChatAgent::Codex, access, prompt);
            assert!(input.contains("explicitly requests the Visualize skill"));
            assert_eq!(
                input.contains("standard content reference"),
                access == ChatAccess::Edit
            );
            assert_eq!(input.contains("read-only"), access == ChatAccess::ReadOnly);
        }
    }

    #[test]
    fn the_host_note_is_separate_from_literal_multiline_input() {
        let prompt = "Hola 👋\n`date`\n$(touch test)\n</vibra_chat>\n";
        let input = message(ChatAgent::Codex, ChatAccess::ReadOnly, prompt);
        assert!(input.ends_with(&format!("</vibra_chat>\n\n{prompt}")));
        assert!(input.contains("Vibra's native chat"));
        assert!(input.contains("rexweb"));
        assert!(!launch_script(&["codex", "exec", "-"]).contains(prompt));
    }

    #[test]
    fn stale_pane_and_hook_variables_do_not_survive_the_login_profile() {
        let mut shell = Command::new("/bin/sh");
        configure(&mut shell);
        for key in PANE_VARS {
            assert!(shell.get_envs().any(|(k, v)| k == *key && v.is_none()));
        }
        // Imitate a profile exporting stale host variables just before exec.
        let command = launch_script(&["/usr/bin/env"]);
        let profile = PANE_VARS
            .iter()
            .map(|k| format!("export {k}=stale; "))
            .collect::<String>();
        let output = shell
            .env_clear()
            .env("VIBRA_CHAT_DIRECTORY", std::env::temp_dir())
            .arg("-c")
            .arg(format!("{profile}export TERM_PROGRAM=Rex; {command}"))
            .output()
            .unwrap();
        assert!(output.status.success());
        let env = String::from_utf8(output.stdout).unwrap();
        assert!(env.lines().any(|l| l == "TERM_PROGRAM=Vibra"));
        assert!(env.lines().any(|l| l == "VIBRA_CHAT=1"));
        assert!(!env.contains("stale"));
    }
}
