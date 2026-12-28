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
    "VIBRA_SESSION_ID",
    "VIBRA_CLI",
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

pub(super) fn message(agent: ChatAgent, access: ChatAccess, prompt: &str) -> String {
    use super::visualize::authoring;
    let mut context = format!(
        r#"<vibra_chat>
This is Vibra's native chat, outside Rex. Do not run rexweb. {}
For an inline visual (@Visualize or $visualize) return a top-level Markdown fence labeled visualize or visualize-wide containing a complete HTML fragment. For a larger prototype, iterative canvas or @Artifact use a vibra-artifact fence with an optional short title after the label. For an interactive data chart use a vibra-chart fence containing only JSON like {{"type":"line","title":"Visits","labels":["Mon","Tue"],"series":[{{"name":"Visits","values":[2,5]}}]}}. Type may be bar or line, with optional unit, up to six equal-length series. Use one fence per visual, below 256 KiB total. Never run terminal publishing commands in this chat.
Use up to four named vibra-artifact fences in a reply for a design board. {}
{}"#,
        authoring::WHEN,
        authoring::BOARD,
        authoring::INTERACTION
    );
    if access == ChatAccess::ReadOnly {
        context.push_str("\nThis chat is read-only. Use fences only. Do not request write access.");
    }
    if agent == ChatAgent::Codex {
        context.push_str("\nCodex Visualize is supported.");
        if visualize::request(prompt).is_some() || authoring::relevant(prompt) {
            if visualize::request(prompt).is_some() {
                context.push_str(" The user explicitly requests the Visualize skill.");
            }
            if let Some(path) = super::visualize::skill_path()
                && let Some(path) = path.to_str().filter(|p| !p.chars().any(char::is_control))
            {
                context.push_str(&format!(
                    " Consult {path:?} for design guidance. Use the delivery rules of this chat."
                ));
            }
        }
        if access == ChatAccess::Edit {
            context.push_str(" For Visualize you may also use the standard content reference for the visualization directory granted to this Codex thread. Otherwise use fences.");
        }
    }
    format!("{context}\n</vibra_chat>\n\n{prompt}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_codex_gets_thread_file_instructions() {
        let prompt = "@Visualize a diagram\n$visualize";
        for access in [ChatAccess::ReadOnly, ChatAccess::Edit] {
            for agent in [ChatAgent::Claude, ChatAgent::Gemini] {
                let input = message(agent, access, prompt);
                assert!(input.ends_with(prompt));
                assert!(input.contains("Proactively"));
                assert!(input.contains("vibra-artifact"));
                assert!(!input.contains("Codex"));
                assert!(!input.contains("standard content reference"));
                assert_eq!(input.contains("read-only"), access == ChatAccess::ReadOnly);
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
