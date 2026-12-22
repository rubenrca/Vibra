// Canvas-only targeting. The existing reviewed follow-up channel is the
// sole output. Never sample text, form values, links or data attributes.
(() => {
    const request = window.openai.sendFollowUpMessage;
    const outline = document.createElement("div");
    outline.setAttribute("aria-hidden", "true");
    outline.style.cssText = "all:initial;position:fixed;z-index:2147483647;pointer-events:none;box-sizing:border-box;outline:2px solid var(--primary);border-radius:4px;background:color-mix(in srgb,var(--primary) 10%,transparent)";
    const clear = () => outline.remove();
    const pick = event => {
        if (!event.isTrusted || !event.altKey || !(event.target instanceof Element)) return null;
        const el = event.target.closest("button,a,label,select,textarea,input,[role=button]") || event.target;
        return el === document.body || el === document.documentElement ? null : el;
    };
    window.addEventListener("pointermove", event => {
        const el = pick(event);
        if (!el) return clear();
        const rect = el.getBoundingClientRect();
        Object.assign(outline.style, {
            left: rect.x + "px", top: rect.y + "px",
            width: rect.width + "px", height: rect.height + "px"
        });
        if (!outline.isConnected) document.documentElement.append(outline);
    }, true);
    window.addEventListener("keyup", event => { if (!event.altKey) clear(); }, true);
    window.addEventListener("blur", clear);
    window.addEventListener("scroll", clear, true);
    document.addEventListener("pointerleave", clear);
    for (const type of ["pointerdown", "mousedown", "click"]) {
        window.addEventListener(type, event => {
            const el = pick(event);
            if (!el || event.button !== 0) return;
            event.preventDefault();
            event.stopImmediatePropagation();
            if (type !== "click") return;
            clear();
            const path = [];
            for (let node = el; node && node !== document.body && path.length < 5; node = node.parentElement) {
                const name = node.localName;
                if (!/^[a-zA-Z][a-zA-Z0-9-]{0,32}$/.test(name)) break;
                let index = 1;
                for (let prev = node.previousElementSibling; prev; prev = prev.previousElementSibling) {
                    if (prev.localName === name) index++;
                }
                path.unshift(name + ":nth-of-type(" + index + ")");
            }
            const at = Math.round(event.clientX) + ", " + Math.round(event.clientY);
            const size = innerWidth + " × " + innerHeight;
            const what = path.length ? "element `" + path.join(" > ") + "`" : "element";
            request({
                title: "Selected element",
                prompt: "In the artifact, update the " + what + " at (" + at + ") in the " + size + " preview. "
            });
        }, true);
    }
})();
