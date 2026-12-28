(initialState, installControls, board) => {
    "use strict";
    // Match the local part of Visualize's widget state API. No tool bridge,
    // navigation, provider credentials or access to the enclosing window.
    for (const name of ["RTCPeerConnection","webkitRTCPeerConnection","WebTransport"]) {
        try { Object.defineProperty(window, name, { value: undefined }); } catch {}
    }
    const emit = (type, value) => parent.postMessage({ type, value }, "*");
    let state = null;
    try {
        state = JSON.parse(new TextDecoder().decode(Uint8Array.from(atob(initialState), c => c.charCodeAt(0))));
    } catch {}
    function save(next, design) {
        const json = JSON.stringify({
            modelContent: next?.modelContent ?? null,
            privateContent: next?.privateContent ?? null,
            vibraDesign: design
        });
        if (new TextEncoder().encode(json).length > 16384) throw new Error("Widget state exceeds 16 KiB.");
        state = JSON.parse(json);
        emit("state", json);
    }
    window.openai = {
        get widgetState() { return state; },
        // A follow-up is a review request. The host never submits model
        // content, sends keystrokes or writes to a clipboard on its own.
        async sendFollowUpMessage({prompt, title} = {}) {
            if (!navigator.userActivation?.isActive) return;
            if (typeof prompt !== "string" || !prompt.trim() || prompt.length > 4096) return;
            emit("followUp", {prompt, title: typeof title === "string" ? title.slice(0, 250) : null});
        },
        async setWidgetState(next) {
            save(next, state?.vibraDesign);
        }
    };
    installControls(state?.vibraDesign, design => save(state, design), board);
    let lastHeight = 0, pending = false;
    function measure() {
        if (pending) return;
        pending = true;
        requestAnimationFrame(() => {
            pending = false;
            const height = Math.ceil(document.body.getBoundingClientRect().height);
            if (height > 0 && height !== lastHeight) {
                lastHeight = height;
                emit("height", height);
            }
        });
    }
    const observer = new ResizeObserver(measure);
    observer.observe(document.body);
    document.addEventListener("DOMContentLoaded", () => {
        const size = document.querySelector("[data-vibra-width],[data-vibra-height]")?.dataset;
        if (size) emit("size", {width: Number(size.vibraWidth), height: Number(size.vibraHeight)});
        window.dispatchEvent(new CustomEvent("openai:set_globals", {
            detail: { globals: { widgetState: state } }
        }));
        measure();
    }, { once: true });
    window.addEventListener("load", measure);
    window.addEventListener("error", e => {
        if (e.target === window || (e.target?.tagName === "SCRIPT" &&
            e.target.id !== "codex-visualization-lucide")) emit("error", true);
    }, true);
    window.addEventListener("unhandledrejection", () => emit("error", true));
}
