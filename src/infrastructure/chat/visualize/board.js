(data) => {
    "use strict";
    const {frames,selected,layout} = data;
    // This is the main document. Frames can describe sizes and picker
    // options, but only the board's own controls can change native state.
    const board = document.querySelector("main");
    const nav = document.createElement("nav");
    nav.setAttribute("aria-label","Board controls");
    document.body.append(nav);
    const menus = document.createElement("div");
    menus.className = "variants";
    nav.append(menus);
    const clamp = (n,min,max) => Math.max(min, Math.min(max,n));
    const valid = (n,def) => Number.isFinite(n) ? clamp(n,-100000,100000) : def;
    const decode = value => new TextDecoder().decode(Uint8Array.from(atob(value), c => c.charCodeAt(0)));
    const button = (text, hint, cls, fn, parent = nav) => {
        const el = document.createElement("button");
        el.className = cls;
        el.textContent = text;
        el.title = hint;
        el.setAttribute("aria-label",hint);
        el.onclick = fn;
        parent.append(el);
        return el;
    };
    let active = frames.find(f => f.id===selected) || frames[0];
    let z = clamp(valid(layout?.z,1),.005,4), cx = valid(layout?.cx,0), cy = valid(layout?.cy,0);
    let auto = layout?.auto !== false;
    let drag = null, space = false, scheduled = false;
    const pad = 112;
    function report(open = false, variant) {
        const positions = {};
        for (const f of frames) if (f.fixed) positions[f.id] = [f.x,f.y];
        const state = JSON.stringify({layout:{z,cx,cy,auto,positions},selected:active.version,open,variant});
        window.webkit.messageHandlers.vibraVisual.postMessage({state});
    }
    // A frame advertises its menus once. Never forward child messages as
    // actions, or interpret titles from the sandbox as HTML.
    function addMenus(f, groups) {
        if (f.menus || !Array.isArray(groups) || !groups.length || groups.length > 8) return;
        const seen = new Set();
        for (const entry of groups) {
            const {group,labels,start} = entry || {};
            if (!Number.isInteger(group) || group < 0 || group >= 8 || seen.has(group) ||
                !Array.isArray(labels) || labels.length < 2 || labels.length > 64 ||
                !Number.isInteger(start) || start < 0 || start >= labels.length ||
                labels.some(s => typeof s !== "string" || s.length > 128)) return;
            seen.add(group);
        }
        f.menus = groups.map(({group,labels,start}) => {
            const bar = document.createElement("div");
            const picker = document.createElement("select");
            picker.setAttribute("aria-label",groups.length === 1 ? "Design variant" : "Design variant "+(group+1));
            labels.forEach((label,i) => {
                const option = document.createElement("option");
                option.textContent = (i+1)+" / "+labels.length+" · "+label;
                picker.append(option);
            });
            picker.selectedIndex = start;
            const select = index => {
                if (active !== f || index < 0 || index >= labels.length) return;
                picker.selectedIndex = index;
                f.view.contentWindow.postMessage({type:"selectVariant",group,index},"*");
                report(false,{group,index});
            };
            picker.onchange = () => select(picker.selectedIndex);
            const step = delta => select((picker.selectedIndex+delta+labels.length)%labels.length);
            button("‹","Previous variant","zoom",()=>step(-1),bar);
            bar.append(picker);
            button("›","Next variant","zoom",()=>step(1),bar);
            return bar;
        });
    }
    let visibleMenus;
    function place() {
        const w = innerWidth, h = innerHeight;
        if (!w || !h) return;
        if (visibleMenus !== active.menus) {
            visibleMenus = active.menus;
            menus.replaceChildren(...(visibleMenus || []));
        }
        // Frames use world coordinates. Keep labels and navigation at native size.
        let y = 0;
        const cols = frames.length <= 3 ? frames.length : Math.ceil(Math.sqrt(frames.length));
        const rows = Math.ceil(frames.length/cols);
        for (let row=0; row<rows; row++) {
            const group = frames.slice(row*cols,(row+1)*cols);
            const rowHeight = Math.max(...group.map(f => f.h));
            let x = 0;
            for (const f of group) {
                if (!f.fixed) {
                    f.x = x + f.w/2;
                    f.y = y + rowHeight/2;
                }
                x = Math.max(x, f.x + f.w/2 + pad);
            }
            y += rowHeight + pad + 80;
        }
        if (auto) {
            const left = Math.min(...frames.map(f=>f.x-f.w/2)), right = Math.max(...frames.map(f=>f.x+f.w/2));
            const top = Math.min(...frames.map(f=>f.y-f.h/2)), bottom = Math.max(...frames.map(f=>f.y+f.h/2));
            const extra = Math.max(0,(nav.offsetHeight || 40)-40);
            z = clamp(Math.min((w-72)/(right-left),(h-144-extra)/(bottom-top)),.005,1);
            cx = (left+right)/2;
            cy = (top+bottom)/2 + (16+extra/2)/z;
        }
        let spacing = 32*z;
        while (spacing < 14) spacing *= 2;
        while (spacing > 30) spacing /= 2;
        board.style.backgroundSize = spacing+"px "+spacing+"px";
        board.style.backgroundPosition = ((w/2-cx*z)%spacing)+"px "+((h/2-cy*z)%spacing)+"px";
        for (const f of frames) {
            const left = w/2+(f.x-cx-f.w/2)*z, top = h/2+(f.y-cy-f.h/2)*z;
            f.el.style.transform = "translate("+left+"px,"+top+"px)";
            f.el.style.width = (f.w*z)+"px";
            f.el.style.height = (f.h*z)+"px";
            f.el.classList.toggle("active",f===active);
            f.el.setAttribute("aria-pressed",String(f===active));
            f.view.style.transform = "scale("+z+")";
            f.view.style.width = f.w+"px";
            f.view.style.height = f.h+"px";
        }
        percent.textContent = Math.round(z*1000)/10+"%";
    }
    function zoom(factor, x=innerWidth/2, y=innerHeight/2) {
        const next = clamp(z*factor,.005,4);
        cx = valid(cx+(x-innerWidth/2)*(1/z-1/next),cx);
        cy = valid(cy+(y-innerHeight/2)*(1/z-1/next),cy);
        z = next;
        auto = false;
        place();
    }
    function fit() { auto = true; place(); report(); }
    button("−","Zoom out","zoom",()=>{zoom(.8);report()});
    const percent = button("100%","Center selected frame at 100%","percent",()=>{
        cx = active.x;
        cy = active.y;
        zoom(1/z);
        report();
    });
    button("+","Zoom in","zoom",()=>{zoom(1.25);report()});
    button("Fit","Fit all frames (F)","",fit);
    button("Arrange","Arrange frames","",()=>{frames.forEach(f=>f.fixed=false);fit()});
    button("Preview","Open selected frame (Enter)","open",()=>report(true));

    window.addEventListener("message",event => {
        if (event.origin !== "null" || !event.source) return;
        const f = frames.find(item => item.view?.contentWindow === event.source);
        if (!f) return;
        const {type,value} = event.data || {};
        if (type==="variants") {
            addMenus(f,value);
        } else if (type==="size") {
            if (Number.isFinite(value?.width) && value.width>0) f.w = clamp(value.width,240,2048);
            if (Number.isFinite(value?.height) && value.height>0) {
                f.manualHeight = true;
                f.h = clamp(value.height,100,6000);
            }
        } else if (type==="height" && !f.manualHeight && Number.isFinite(value) && value>0) {
            const h = clamp(Math.ceil(value),100,6000);
            if (h === f.h) return;
            f.h = h;
        } else return;
        if (!scheduled) {
            scheduled = true;
            requestAnimationFrame(()=>{scheduled=false;place()});
        }
    });
    for (const f of frames) {
        const pos = layout?.positions?.[f.id];
        f.fixed = Array.isArray(pos) && pos.length===2 && pos.every(Number.isFinite);
        if (f.fixed) { f.x = valid(pos[0],0); f.y = valid(pos[1],0); }
        f.w = 1080;
        f.h = 700;
        const el = f.el = document.createElement("article");
        el.tabIndex = 0;
        el.setAttribute("role","button");
        el.setAttribute("aria-label",f.title+" · Version "+f.version);
        el.title = f.title+" · Double-click to preview";
        const label = document.createElement("header");
        const name = document.createElement("span");
        name.textContent = f.title;
        label.append(name);
        const card = document.createElement("section");
        const view = f.view = document.createElement("iframe");
        view.setAttribute("sandbox","allow-scripts");
        view.setAttribute("allow","camera 'none'; microphone 'none'; geolocation 'none'; clipboard-read 'none'; clipboard-write 'none'; display-capture 'none'; payment 'none'; fullscreen 'none'");
        view.referrerPolicy = "no-referrer";
        view.inert = true;
        view.tabIndex = -1;
        view.title = f.title;
        view.srcdoc = decode(f.payload);
        delete f.payload;
        card.append(view);
        el.append(label,card);
        board.append(el);
        el.ondblclick = () => {active=f; report(true)};
        el.onkeydown = e => {
            if (e.key === "Enter") {e.preventDefault();active=f;report(true)}
            if (e.key === " ") {e.preventDefault();active=f;place();report()}
        };
    }
    board.onpointerdown = e => {
        if (e.button!==0 && e.button!==1) return;
        const f = !space && e.button===0 && frames.find(f=>f.el.contains(e.target));
        if (f) active = f;
        drag = {id:e.pointerId, f, x:e.clientX, y:e.clientY, ox:f?f.x:cx, oy:f?f.y:cy};
        (f?f.el:board).setPointerCapture(e.pointerId);
        board.classList.add("drag");
        place();
    };
    board.onpointermove = e => {
        if (drag?.id!==e.pointerId) return;
        const dx = (e.clientX-drag.x)/z, dy = (e.clientY-drag.y)/z;
        if (!drag.moved && Math.hypot(dx*z,dy*z)<3) return;
        drag.moved = true;
        auto = false;
        if (drag.f) {
            frames.forEach(f=>f.fixed=true);
            drag.f.x = valid(drag.ox+dx,drag.ox);
            drag.f.y = valid(drag.oy+dy,drag.oy);
        } else {
            cx = valid(drag.ox-dx,cx);
            cy = valid(drag.oy-dy,cy);
        }
        place();
    };
    board.onlostpointercapture = board.onpointercancel = board.onpointerup = e => {
        if (drag?.id!==e.pointerId) return;
        drag = null;
        board.classList.remove("drag");
        report();
    };
    let wheelTimer;
    board.addEventListener("wheel",e=>{
        e.preventDefault();
        if (e.ctrlKey || e.metaKey) zoom(Math.exp(-e.deltaY*.01),e.clientX,e.clientY);
        else {
            auto = false;
            cx = valid(cx+e.deltaX/z,cx);
            cy = valid(cy+e.deltaY/z,cy);
            place();
        }
        clearTimeout(wheelTimer);
        wheelTimer = setTimeout(()=>report(),80);
    },{passive:false});
    let gesture = 1;
    board.addEventListener("gesturestart",e=>{e.preventDefault();gesture=1});
    board.addEventListener("gesturechange",e=>{
        e.preventDefault();
        if (Number.isFinite(e.scale) && e.scale>0) {zoom(e.scale/gesture,e.clientX,e.clientY);gesture=e.scale}
    });
    board.addEventListener("gestureend",e=>{e.preventDefault();report()});
    window.addEventListener("keydown",e=>{
        if (e.altKey || e.ctrlKey || e.metaKey || menus.contains(e.target)) return;
        if (e.key===" ") space = true;
        if (e.key.toLowerCase()==="f") fit();
        if (e.key==="ArrowRight" || e.key==="ArrowLeft") {
            e.preventDefault();
            const step = e.key==="ArrowRight" ? 1 : -1;
            active = frames[(frames.indexOf(active)+step+frames.length)%frames.length];
            if (!auto) { cx=active.x; cy=active.y; }
            place();
            active.el.focus({preventScroll:true});
            report();
        }
        if (e.key==="+" || e.key==="=" || e.key==="-") { zoom(e.key==="-" ? .8 : 1.25); report(); }
        if (e.key==="Enter" && e.target===document.body) report(true);
    });
    window.addEventListener("keyup",e=>{if (e.key===" ") space=false});
    window.addEventListener("blur",()=>{space=false});
    window.addEventListener("resize",place);
    place();
}
