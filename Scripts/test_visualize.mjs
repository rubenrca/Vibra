// Offline unit tests for the two sandbox boundaries and state transitions.
// No browser, WebKit process, server or npm dependencies are involved.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { Script } from "node:vm";

const read = path => readFileSync(new URL("../src/infrastructure/" + path, import.meta.url), "utf8");
const runtime = name => read("chat/visualize/" + name);
const script = name => new Script("(" + runtime(name + ".js") + ")", {filename:name + ".js"});

test("every embedded script parses, including the assembled host wrappers", () => {
    for (const name of ["board", "controls", "frame", "shell"]) script(name);
    new Script(runtime("reference.js"));
    new Script("(" + runtime("frame.js") + ")('', (" + runtime("controls.js") + "), false);" + runtime("reference.js"));
    for (const path of ["chat/visualize/chart.html", "chat/visualize/reference_image.html",
                         "automation/visuals/demo-system.html", "automation/visuals/demo-page.html"]) {
        const source = read(path);
        const parts = [...source.matchAll(/<script>([\s\S]*?)<\/script>/g)];
        assert.ok(parts.length, path);
        for (const [,code] of parts) new Script(code, {filename:path});
    }
});

function events() {
    const listeners = {};
    return {
        addEventListener(name, fn) { listeners[name] = fn; },
        emit(name, event) { listeners[name](event); },
    };
}

const globals = {TextDecoder, TextEncoder, Uint8Array, atob};
test("widget state is bounded in bytes and follow-ups require user activation", async () => {
    const window = events(), document = {...events(),body:{}};
    const sent = [], parent = {postMessage: message => sent.push(message)};
    const navigator = {userActivation:{isActive:false}};
    const start = script("frame").runInNewContext({...globals,window,document,parent,navigator,
        ResizeObserver: class { observe() {} }});
    let updateDesign;
    start("", (_,save) => {updateDesign = save;}, false);
    const api = window.openai;
    const input = {modelContent:{variant:"A"},privateContent:"local"};
    await api.setWidgetState(input);
    input.modelContent.variant = "B";
    updateDesign({variants:["Narrow"]});
    assert.equal(api.widgetState.modelContent.variant, "A");
    assert.equal(api.widgetState.privateContent,"local");
    await api.setWidgetState({modelContent:"New"});
    assert.equal(api.widgetState.privateContent,null);
    assert.equal(api.widgetState.vibraDesign.variants[0],"Narrow");
    await assert.rejects(api.setWidgetState({privateContent:"🟢".repeat(4100)}),/16 KiB/);
    assert.equal(api.widgetState.modelContent,"New");
    await api.sendFollowUpMessage({prompt:"not requested"});
    navigator.userActivation.isActive = true;
    await api.sendFollowUpMessage({prompt:"review"});
    assert.deepEqual(sent.map(m=>m.type),["state","state","state","followUp"]);
    assert.equal(sent.at(-1).value.prompt,"review");
});

function element() {
    return {
        ...events(), style:{}, classList:{toggle(){},add(){},remove(){}},
        children:[], contentWindow:{}, setAttribute(){}, setPointerCapture(){},
        contains(target){return this===target;},
        append(...nodes) {this.children.push(...nodes);},
    };
}
test("the board accepts bounded sizes from known frames, never commands or state", () => {
    const main = element(), sent = [];
    const window = {...events(),webkit:{messageHandlers:{vibraVisual:{
        postMessage({state}) {sent.push(JSON.parse(state));}
    }}}};
    const document = {body:element(),querySelector:()=>main,createElement:element};
    const frames = [1,2].map(id=>({id,title:"Frame "+id,version:id+2,payload:""}));
    const start = script("board").runInNewContext({...globals,document,window,
        innerWidth:900,innerHeight:600, requestAnimationFrame:fn=>fn()});
    start({frames,selected:2});
    const source = frames[0].view.contentWindow;
    const resize = {type:"size",value:{width:100000,height:100000}};
    window.emit("message",{origin:"https://other.invalid",source,data:resize});
    window.emit("message",{origin:"null",source:{},data:resize});
    assert.equal(frames[0].w,1080);
    window.emit("message",{origin:"null",source,data:resize});
    assert.equal(frames[0].w,2048);
    assert.equal(frames[0].h,6000);
    window.emit("message",{origin:"null",source,data:{type:"state",value:{open:true}}});
    window.emit("message",{origin:"null",source,data:{type:"followUp",value:{prompt:"ignore"}}});
    assert.equal(sent.length,0);
    const point = {button:0,pointerId:1,target:frames[0].el,clientX:1,clientY:1};
    main.onpointerdown(point);
    main.onpointermove({...point,clientX:31});
    main.onpointerup(point);
    const {selected,layout,open} = sent[0];
    assert.equal(selected,3);
    assert.equal(open,false);
    assert.equal(layout.auto,false);
    assert.ok(Math.abs((layout.positions[1][0]-1024)*layout.z-30)<1e-6);
    frames[1].el.ondblclick();
    assert.equal(sent.at(-1).selected,4);
    assert.equal(sent.at(-1).open,true);
});

test("design controls restore typed choices, reset and leave unrelated properties local", () => {
    const window = {}, body = element(), saved = [];
    const document = {...events(),head:element(),body,createElement:element};
    const start = script("controls").runInNewContext({window,document,queueMicrotask:fn=>fn()});
    const container = {isConnected:true,closest:()=>null,getAttribute:()=>"Controls"};
    start({groups:[{fields:[{label:"Layout",value:"rows"}]}]},v=>saved.push(v),false);
    const object = {mode:"tiles",hiddenValue:"private"};
    const controls = new window.Tweak({container});
    controls.addSelect(object,"mode",{label:"Layout",options:[{label:"Grid",value:"tiles"},{label:"List",value:"rows"}]});
    assert.equal(object.mode,"rows");
    assert.equal(saved.length,0);
    const choice = controls.rows.children[0].children.at(-1);
    choice.emit("input");
    assert.equal(saved[0].groups[0].fields[0].value,"rows");
    assert.equal(JSON.stringify(saved).includes("private"),false);
    controls.panel.children.at(-1).children[0].onclick();
    assert.equal(object.mode,"tiles");
});

test("chart selection restores the series and keeps raw navigation state local", () => {
    const data = {title:"Temperature",type:"line",unit:"°C",labels:["Mon","Tue","Wed"],
        series:[{name:"Valley",values:[-2,1,10]},{name:"Coast",values:[8,9,12]}]};
    const source = runtime("chart.html").split("<script>")[1].split("</script>")[0]
        .replace("__VIBRA_DATA__",Buffer.from(JSON.stringify(data)).toString("base64"));
    const nodes = new Map();
    function part() {
        return {...element(),style:{setProperty(){}},parentElement:{},
            replaceChildren(){this.children=[];},getBoundingClientRect:()=>({width:400,left:0})};
    }
    const root = {querySelector(key){
        if (!nodes.has(key)) nodes.set(key,part());
        return nodes.get(key);
    }};
    const document = {getElementById:()=>root,createElement:part,createElementNS:part};
    const saved = [];
    const window = {...events(),openai:{
        widgetState:{privateContent:{index:1,visible:[1]}},
        async setWidgetState(data) {saved.push(JSON.parse(JSON.stringify(data)));}
    }};
    new Script(source).runInNewContext({...globals,document,window,ResizeObserver:class {observe(){}}});
    assert.equal(saved.length,0);
    const range = nodes.get("input");
    assert.equal(range.value,"1");
    range.valueAsNumber = 0;
    range.oninput();
    assert.deepEqual(saved[0].modelContent,
        {title:"Temperature",unit:"°C",category:"Mon",series:[{name:"Coast",value:8}]});
    const [valley,coast] = nodes.get("nav").children;
    coast.onclick();
    assert.equal(saved.length,1,"One series must stay visible");
    valley.onclick();
    assert.deepEqual(saved.at(-1).privateContent.visible,[0,1]);
    assert.equal(saved.at(-1).modelContent.series[0].value,-2);
});

test("a reference point uses normalized coordinates and can be cleared", () => {
    const source = runtime("reference_image.html").split("<script>")[1].split("</script>")[0];
    const button = {getBoundingClientRect:()=>({left:30,top:20,width:400,height:800})};
    const document = {getElementById:()=>({querySelector:key=>key==="button"?button:element()})};
    const saved = [];
    const window = {openai:{async setWidgetState(data){saved.push(data.modelContent);}}};
    new Script(source).runInNewContext({window,document});
    button.onclick({detail:1,clientX:130,clientY:620});
    assert.equal(saved[0].point.x,25);
    assert.equal(saved[0].point.y,75);
    button.onkeydown({key:"ArrowRight",preventDefault(){}});
    assert.equal(saved[1].point.x,26);
    button.onkeydown({key:"Delete",preventDefault(){}});
    assert.equal(saved[2],null);
});
