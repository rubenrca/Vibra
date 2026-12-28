(saved, save, board) => {
    "use strict";
    // Controls live in the same isolated frame as the prototype. Bind only
    // named values, never serialize entire objects, DOM nodes, or callbacks.
    const groups = [], variants = [];
    const create = (parent, tag, text) => {
        const node = document.createElement(tag);
        if (text != null) node.textContent = text;
        parent.append(node);
        return node;
    };
    const style = create(document.head, "style");
    style.textContent = [
        ".vibra-options{box-sizing:border-box;color:var(--foreground);background:var(--background);border-top:1px solid var(--border);padding:10px 12px;font:13px/1.4 -apple-system,sans-serif;position:sticky;bottom:0;z-index:10;max-height:52vh;overflow:auto}",
        ".vibra-options summary{cursor:pointer;font-weight:500}",
        ".vibra-options button{border:1px solid var(--border);border-radius:7px;color:var(--foreground);background:var(--background);padding:4px 10px;font:inherit;cursor:pointer}",
        ".vibra-options footer{display:flex;justify-content:end;margin-top:12px}",
        ".vibra-options[hidden]{display:none!important}",
        ".vibra-options label{margin-top:10px;display:flex;flex-wrap:wrap;gap:8px;align-items:center;justify-content:space-between}",
        ".vibra-options :is(select,input){accent-color:var(--primary);min-width:0;max-width:100%;font:inherit}",
        ".vibra-options input[type=range]{width:min(200px,45%)}",
        ".vibra-options output{font-variant-numeric:tabular-nums}",
        ".vibra-variants{display:flex;align-items:center;justify-content:center;gap:8px;margin:10px auto}",
        ".vibra-variants select{min-width:0;max-width:72%;font:inherit}",
        ".vibra-variants button{cursor:pointer;color:var(--foreground);background:var(--background);border:1px solid var(--border);border-radius:8px;min-width:30px;min-height:30px}"
    ].join("");
    function refresh(persist) {
        const choices = [];
        groups.forEach((group, i) => {
            if (!group) return;
            const inactive = group.container.closest("[hidden]") || !group.container.isConnected;
            group.panel.hidden = board || !!inactive;
            choices[i] = {
                name:group.name,
                active:!inactive,
                fields:group.readers.map(read => read())
            };
        });
        if (persist) save({variants:variants.map(root => root.dataset.activeVariant), groups:choices});
    }
    window.Tweak = class Tweak {
        constructor({container = document.body, onChange} = {}) {
            this.container = container;
            this.onChange = onChange;
            this.name = container.getAttribute("aria-label") || "Design controls";
            this.index = groups.push(this)-1;
            this.supported = true;
            this.readers = [];
            this.resets = [];
            this.panel = create(document.body,"details");
            this.panel.className = "vibra-options";
            create(this.panel,"summary",this.name);
            this.rows = create(this.panel,"div");
            const reset = create(create(this.panel,"footer"),"button","Reset changes");
            reset.type = "button";
            reset.onclick = () => {
                this.resets.forEach(reset => reset());
                this.onChange?.();
                refresh(true);
            };
            refresh(false);
        }
        addSlider(state, key, options) { return this.bind("range",state,key,options); }
        addColorPicker(state, key, options) { return this.bind("color",state,key,options); }
        addToggle(state, key, options) { return this.bind("checkbox",state,key,options); }
        addSelect(state, key, options) { return this.bind("select",state,key,options); }
        bind(type, state, key, opts = {}) {
            if (this.readers.length >= 12) return this;
            const row = create(this.rows,"label");
            const label = opts.label || key;
            const title = create(row,"span",label+" ");
            const output = create(title,"output");
            const field = create(row,type === "select" ? "select" : "input");
            const choices = Array.isArray(opts.options) ? opts.options.slice(0,12) : [];
            const values = choices.map(opt => typeof opt === "string" ? opt : opt.value);
            if (type === "select") {
                choices.forEach(choice => create(field,"option",typeof choice === "string" ? choice : choice.label));
            } else {
                field.type = type;
                if (type === "range") {
                    field.min = opts.min ?? 0;
                    field.max = opts.max ?? 100;
                    field.step = opts.step ?? 1;
                }
            }
            const stored = saved?.groups?.[this.index]?.fields?.[this.readers.length];
            const restore = stored?.label === label && typeof stored.value === typeof state[key];
            const original = state[key];
            const assign = value => {
                if (type === "checkbox") field.checked = !!value;
                else if (type === "select") field.selectedIndex = Math.max(0,values.indexOf(value));
                else field.value = String(value);
            };
            assign(restore ? stored.value : original);
            const read = () => {
                if (type === "checkbox") return field.checked;
                if (type === "select") return values[field.selectedIndex];
                if (type === "range") return field.valueAsNumber;
                return field.value;
            };
            const show = () => {
                if (type === "range") output.textContent = read() + (opts.unit || "");
            };
            this.readers.push(() => ({label,value:read()}));
            this.resets.push(() => {assign(original); state[key] = read(); show();});
            const change = persist => {
                state[key] = read();
                show();
                this.onChange?.();
                refresh(persist);
            };
            field.addEventListener("input", () => change(true));
            show();
            if (restore) queueMicrotask(() => change(false));
            return this;
        }
        dispose() {
            this.panel.remove();
            groups[this.index] = null;
        }
    };
    // Respect an installed kit's carousel. Supply accessible navigation
    // offline and remember the visible variant together with design edits.
    document.addEventListener("DOMContentLoaded", () => {
        for (const root of document.querySelectorAll(".viz-carousel")) {
            const panels = Array.from(root.querySelectorAll(":scope > [data-variant]"));
            if (panels.length < 2) continue;
            const previous = saved?.variants?.[variants.push(root)-1];
            const start = Math.max(0, panels.findIndex(p => p.dataset.variant === previous));
            const kit = root.querySelector(":scope > .viz-carousel-controls");
            if (kit) {
                const options = kit.querySelectorAll(".viz-carousel-options button");
                if (start) options[start]?.click();
            } else {
                const bar = create(root,"nav");
                bar.className = "vibra-variants";
                const prev = create(bar,"button","‹"), picker = create(bar,"select"), next = create(bar,"button","›");
                prev.type = next.type = "button";
                prev.setAttribute("aria-label","Previous variant");
                next.setAttribute("aria-label","Next variant");
                picker.setAttribute("aria-label","Design variant");
                panels.forEach((p,i) => create(picker,"option",(i+1)+" / "+panels.length+" · "+p.dataset.variant));
                const select = i => {
                    picker.selectedIndex = i;
                    panels.forEach((p,k) => { p.hidden = i !== k; });
                    root.dataset.activeVariant = panels[i].dataset.variant;
                };
                prev.onclick = () => select((picker.selectedIndex+panels.length-1)%panels.length);
                next.onclick = () => select((picker.selectedIndex+1)%panels.length);
                picker.onchange = () => select(picker.selectedIndex);
                select(start);
            }
            new MutationObserver(() => refresh(true)).observe(root,{attributeFilter:["data-active-variant"]});
        }
        // Put controls below the finished fragment even if the model created
        // them in a script nested inside the mockup.
        for (const group of groups) if (group) document.body.append(group.panel);
        refresh(false);
    }, {once:true});
}
