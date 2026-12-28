use super::*;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use std::{
    io::Write,
    os::unix::fs::symlink,
    process::{Command, Stdio},
};

struct Fixture(PathBuf);

#[test]
fn board_keeps_untrusted_code_state_and_titles_out_of_the_native_document() {
    let title = "</script><script>title()</script>";
    let body = "<script>window.frameExample()</script>";
    let frame = BoardFrame {
        id: 4,
        version: 7,
        title: title.to_owned(),
        document: Arc::new(Document::new(body.into(), None).unwrap()),
        state: r#"{"privateContent":"sample data"}"#.into(),
    };
    let html = Document::board_html(
        Theme::default(),
        vec![frame],
        4,
        serde_json::json!({"camera":title}),
    );
    assert_eq!(html.matches("</script>").count(), 1);
    for snippet in [title, body, "sample data", "allow-same-origin", "https://"] {
        assert!(!html.contains(snippet), "{snippet}");
    }
    assert!(html.contains("connect-src 'none'"));
    let json = html
        .rsplit_once(")({")
        .unwrap()
        .1
        .strip_suffix(")</script></body></html>")
        .unwrap();
    let payload: serde_json::Value = serde_json::from_str(&format!("{{{json}")).unwrap();
    assert_eq!(payload["selected"], 4);
    assert_eq!(payload["frames"][0]["title"], title);
    let child = String::from_utf8(
        STANDARD
            .decode(payload["frames"][0]["payload"].as_str().unwrap())
            .unwrap(),
    )
    .unwrap();
    assert!(child.contains(body));
    assert!(child.contains("frame-src 'none'"));
    assert!(!child.contains("messageHandlers.vibraVisual"));
}

#[test]
fn chart_values_cannot_become_executable_markup() {
    let title = "</script><script>alert(999)</script>";
    let spec = serde_json::json!({"title":title,"type":"bar","labels":[title],
        "series":[{"name":"Count","values":[9]}]})
    .to_string();
    let document = load(Source::Chart(spec.clone().into()), None).unwrap();
    assert!(!document.fragment.contains(title));
    assert!(document.fragment.contains(&STANDARD.encode(&spec)));
    assert!(!document.uses_libraries);
    assert!(load(Source::Chart("{}".into()), None).is_none());
}
impl Fixture {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("vibra-visualize-{}", Uuid::new_v4()));
        fs::create_dir(&path).unwrap();
        Self(path.canonicalize().unwrap())
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

#[test]
fn fragment_must_be_a_bounded_regular_file_in_its_original_thread() {
    let root = Fixture::new();
    let home = root.0.as_path();
    let thread = Uuid::parse_str("019b5750-7c72-7777-8050-07645fda4e5b").unwrap();
    let other = Uuid::parse_str("019b5750-7c72-7777-8050-07645fda4e5a").unwrap();
    let dir = thread_root(home, thread).unwrap();
    fs::create_dir_all(&dir).unwrap();
    let file = dir.join("example.html");
    fs::write(&file, "<div>Test</div>").unwrap();
    for name in [file.to_str().unwrap(), "example.html"] {
        assert_eq!(
            fragment(home, thread, name).as_deref(),
            Some("<div>Test</div>")
        );
        assert!(fragment(home, other, name).is_none());
    }
    for invalid in [
        "../example.html",
        "./example.html",
        "example.html?query",
        "/tmp/example.html",
        "folder/example.html",
        "a..b.html",
        "example.htm",
        "",
    ] {
        assert_eq!(fragment(home, thread, invalid), None, "{invalid}");
    }
    assert!(thread_root(home, Uuid::new_v4()).is_none());
    let outside = home.join("private.html");
    fs::write(&outside, "private").unwrap();
    symlink(&outside, dir.join("link.html")).unwrap();
    fs::hard_link(&outside, dir.join("hard.html")).unwrap();
    fs::create_dir(dir.join("directory.html")).unwrap();
    fs::write(dir.join("huge.html"), vec![b'X'; MAX_BYTES + 1]).unwrap();
    fs::write(dir.join("nul.html"), b"foo\0bar").unwrap();
    for file in [
        "link.html",
        "hard.html",
        "directory.html",
        "huge.html",
        "nul.html",
    ] {
        assert!(fragment(home, thread, file).is_none(), "{file}");
    }
    let alias_dir = thread_root(home, other).unwrap();
    symlink(&dir, alias_dir).unwrap();
    assert!(fragment(home, other, "example.html").is_none());
}

#[test]
fn reads_only_installed_visualize_assets_with_a_fragment_slot() {
    let root = Fixture::new();
    let path = root.0.join("plugins/cache/openai-curated-remote/visualize");
    for version in ["1.0.9", "1.0.12", "current"] {
        let skill = path.join(version).join("skills/visualize");
        fs::create_dir_all(skill.join("assets")).unwrap();
        fs::write(skill.join("SKILL.md"), "---\nname: visualize\n---").unwrap();
        fs::write(skill.join("assets/visualize.css"), version).unwrap();
        fs::write(skill.join("assets/visualize.html"), document::SLOT).unwrap();
    }
    let (style, _) = kit(Some(&root.0)).unwrap();
    assert_eq!(style, "1.0.12");
    fs::write(
        path.join("1.0.12/skills/visualize/assets/visualize.html"),
        "no slot",
    )
    .unwrap();
    assert!(kit(Some(&root.0)).is_none());
}

fn inner(doc: &str) -> String {
    let b64 = doc
        .rsplit_once(")(\"")
        .unwrap()
        .1
        .split_once("\")</script>")
        .unwrap()
        .0;
    String::from_utf8(STANDARD.decode(b64).unwrap()).unwrap()
}

#[test]
fn document_keeps_model_text_and_saved_state_out_of_the_outer_page() {
    let text = "</script></iframe><script>window.inlineSample=42</script>";
    let document = Document::new(text.into(), None).unwrap();
    let html = document.html(Theme::default(), true, "</script>state-attack");
    assert!(!html.contains("inlineSample") && !html.contains("state-attack"));
    assert!(html.contains("sandbox=\"allow-scripts\""));
    assert!(!html.contains("allow-same-origin") && !html.contains("allow-popups"));
    assert!(html.contains("event.source !== frame.contentWindow"));
    let frame = inner(&html);
    assert!(frame.contains(text));
    assert!(frame.contains("connect-src 'none'"));
    assert!(frame.contains("frame-src 'none'"));
    assert!(!frame.contains("state-attack"));
    assert!(!frame.contains("https://cdn.jsdelivr.net"));
}

#[test]
fn exported_artifact_is_a_fresh_offline_copy_in_the_same_sandbox() {
    let content = r#"<script src="https://cdn.jsdelivr.net/demo.js"></script><p>Demo</p>"#;
    let doc = Document::new(content.into(), None).unwrap();
    let preview = doc.html(Theme::default(), true, "private local state");
    let copy = doc.export_html(Theme::default());
    assert!(preview.contains("window.webkit"));
    assert!(!copy.contains("window.webkit"));
    assert!(copy.contains(r#"sandbox="allow-scripts""#));
    assert!(!copy.contains("allow-same-origin"));
    assert!(!copy.contains("https://cdn.jsdelivr.net"));
    let frame = inner(&copy);
    assert!(frame.contains(content));
    assert!(!frame.contains(&STANDARD.encode("private local state")));
    assert!(frame.contains("connect-src 'none'"));
    assert_eq!(frame.matches("https://cdn.jsdelivr.net").count(), 1);
}

#[test]
fn external_libraries_require_separate_consent_and_never_enable_fetch() {
    let library = "https://cdn.jsdelivr.net";
    let doc = Document::new(
        format!(r#"<script src="{library}/example"></script>"#).into(),
        None,
    )
    .unwrap();
    assert!(doc.uses_libraries);
    for consent in [false, true] {
        let outer = doc.html(Theme::default(), consent, "");
        let iframe = inner(&outer);
        for html in [&outer, &iframe] {
            let policy = html
                .split("Content-Security-Policy\" content=\"")
                .nth(1)
                .unwrap()
                .split('"')
                .next()
                .unwrap();
            assert_eq!(policy.contains(library), consent);
            assert!(policy.contains("connect-src 'none'"));
            assert!(policy.contains("form-action 'none'"));
        }
    }
}

#[test]
#[ignore = "runs the native WebKit IPC probe in a dedicated macOS process"]
fn actual_webkit_bridge_accepts_only_the_sandboxed_state_channel() {
    let fixture = Fixture::new();
    let executable = fixture.0.join("visualize-smoke");
    let compile = Command::new("clang")
        .args([
            "-fobjc-arc",
            "-fblocks",
            "-Wall",
            "-Werror",
            "-framework",
            "WebKit",
            "-framework",
            "AppKit",
            "native/visualize_bridge.m",
            "native/visualize_smoke.m",
            "-o",
        ])
        .arg(&executable)
        .status()
        .unwrap();
    assert!(compile.success());
    let probe = r#"<script>
        let isolated = false;
        try { parent.document.title = "wrong"; } catch { isolated = true; }
        try {
            window.webkit.messageHandlers.vibraVisual.postMessage({state:'{"modelContent":"forged"}'});
        } catch {}
        window.openai.sendFollowUpMessage({prompt:'An unsolicited suggestion'});
        parent.postMessage({type:'followUp', value:{prompt:'Forged gesture'}}, '*');
        const answer = window.openai.widgetState.privateContent + 1;
        window.openai.setWidgetState({modelContent: isolated ? "ready" : "not isolated", privateContent:answer});
        </script>"#;
    let installed = kit(home().as_deref());
    for assets in std::iter::once(None).chain(installed.map(Some)) {
        let doc = Document::new(probe.into(), assets).unwrap();
        let state = r#"{"privateContent":41}"#;
        for (canvas, html) in [
            (false, doc.html(Theme::default(), false, state)),
            (true, doc.canvas_html(Theme::default(), false, state)),
        ] {
            let mut command = Command::new(&executable);
            if canvas {
                command.arg("--canvas");
            }
            let mut child = command.stdin(Stdio::piped()).spawn().unwrap();
            child
                .stdin
                .take()
                .unwrap()
                .write_all(html.as_bytes())
                .unwrap();
            assert!(child.wait().unwrap().success());
        }
    }
}

#[test]
fn a_file_selected_by_the_user_can_be_previewed_without_trusting_a_terminal_path() {
    let root = Fixture::new();
    let path = root.0.join("My selected file.html");
    let content = "<div id='widget'>Selected content</div>";
    fs::write(&path, content).unwrap();
    assert!(ArtifactTarget::link(&format!("file://{}", path.display())).is_none());
    assert!(
        load(
            Source::File(path.to_string_lossy().to_string()),
            Some(Uuid::new_v4())
        )
        .is_none()
    );
    let target = ArtifactTarget::selected(path.clone());
    let loaded = load(target.visual.source, target.thread).unwrap();
    assert_eq!(loaded.fragment.as_ref(), content);
    assert_eq!(target.visual.title, "My selected file");
    let alias = root.0.join("symlink.html");
    symlink(&path, &alias).unwrap();
    assert!(selected_fragment(&alias).is_none());
    let text = root.0.join("file.txt");
    fs::write(&text, content).unwrap();
    assert!(selected_fragment(&text).is_none());
    fs::File::create(&path)
        .unwrap()
        .set_len(MAX_BYTES as u64 + 1)
        .unwrap();
    assert!(selected_fragment(&path).is_none());
}

#[test]
fn element_references_are_only_available_inside_the_interactive_canvas() {
    let doc = Document::new("<input>".into(), None).unwrap();
    let canvas = inner(&doc.canvas_html(Theme::default(), false, ""));
    let exported = inner(&doc.export_html(Theme::default()));
    let inline = inner(&doc.html(Theme::default(), false, ""));
    assert!(!exported.contains("Selected element"));
    assert!(!inline.contains("Selected element"));
    assert!(canvas.contains("Selected element"));
    assert!(canvas.contains("!event.isTrusted || !event.altKey"));
    assert!(canvas.contains("navigator.userActivation?.isActive"));
    assert!(!canvas.contains("messageHandlers."));
}
