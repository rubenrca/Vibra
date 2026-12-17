(documentData) => {
    "use strict";
    const frame = document.getElementById("visual");
    // Only this shell can submit messages. Coalesce updates from the iframe
    // before crossing into AppKit, and never evaluate data from that channel.
    let height = null, state = null, followUp = null, error = false, pending = false;
    window.addEventListener("message", event => {
        if (event.source !== frame.contentWindow || event.origin !== "null") return;
        const { type, value } = event.data ?? {};
        if (type === "height" && Number.isFinite(value) && value > 0) {
            height = Math.min(Math.ceil(value), 100000);
        } else if (type === "state" && typeof value === "string" && value.length <= 16384) {
            state = value;
        } else if (type === "followUp" && navigator.userActivation?.isActive &&
            typeof value?.prompt === "string" && value.prompt.length <= 4096) {
            followUp = JSON.stringify({
                prompt: value.prompt,
                title: typeof value.title === "string" ? value.title.slice(0, 250) : null
            });
        } else if (type === "error") {
            error = true;
        } else return;
        if (pending) return;
        pending = true;
        setTimeout(() => {
            pending = false;
            window.webkit.messageHandlers.vibraVisual.postMessage({height, state, error, followUp});
            height = state = followUp = null;
            error = false;
        }, 60);
    });
    frame.srcdoc = new TextDecoder().decode(Uint8Array.from(atob(documentData), c => c.charCodeAt(0)));
}
