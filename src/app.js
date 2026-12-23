"use strict";
const invoke = window.__TAURI__?.core?.invoke;
const DEMO = !invoke;
const $ = (id) => document.getElementById(id);

const THEMES = ["black","dark-green","navy","dark-gray","caramel","light-gray","slate","beige-pink","lavender","clean-white"];
const I18N = {
  en:{top:"Always on top",click:"Click-through",auto:"Start on login",lines:"Lines",font:"Font px",
      opacity:"Opacity",interval:"Refresh ms",disk:"Disk path",theme:"Theme",lang:"Language",
      clickhint:"Click-through: hover the ⚙ corner, or use the tray icon, to get clicks back.",
      resetpos:"Reset position",
      save:"Save",close:"Close",quit:"Quit",saved:"✅ Saved",saving:"⏳ Saving…",saveFailed:"❌ Save failed: ",resetting:"⏳ Resetting position…",resetDone:"✅ Position reset",resetFailed:"❌ Reset failed: ",quitting:"⏳ Quitting…",quitFailed:"❌ Quit failed: ",readFailed:"❌ Cannot read system info",recovered:"✅ Reading again",settingsFailed:"❌ Cannot load settings: "},
  ko:{top:"항상 위",click:"클릭 통과",auto:"로그인 시 시작",lines:"줄 수",font:"글자 크기",
      opacity:"투명도",interval:"갱신 ms",disk:"디스크 경로",theme:"테마",lang:"언어",
      clickhint:"클릭 통과 중에는 ⚙ 모서리에 마우스를 올리거나 트레이 아이콘으로 다시 클릭할 수 있어요.",
      resetpos:"위치 초기화",
      save:"저장",close:"닫기",quit:"종료",saved:"✅ 저장했어요",saving:"⏳ 저장 중…",saveFailed:"❌ 저장 실패: ",resetting:"⏳ 위치 초기화 중…",resetDone:"✅ 위치를 초기화했어요",resetFailed:"❌ 위치 초기화 실패: ",quitting:"⏳ 종료 중…",quitFailed:"❌ 종료 실패: ",readFailed:"❌ 시스템 정보를 못 읽고 있어요",recovered:"✅ 다시 읽고 있어요",settingsFailed:"❌ 설정을 못 불러왔어요: "},
};

let settings = {theme:"black",lang:"en",always_on_top:true,click_through:false,opacity:0.88,
  interval_ms:1000,lines:1,font_px:11,disk_path:"/",pos_x:null,pos_y:null,width:430,autostart:false};
let timer = null, expanded = false;
let readFailures = 0;
// Common progress spec, strip-sized: no popup over the numbers.
// Work state is a status phrase in the settings panel (#msg), and a
// persistent read failure also turns the gear into ⚠ with a title.
function dict(){ return I18N[settings.lang] || I18N.en; }
function setMsg(text, kind){
  const el = $("msg");
  el.textContent = text || "";
  el.className = kind || "";
}
function setWarn(on, title){
  $("gear").textContent = on ? "⚠" : "⚙";
  $("strip").title = title || "Drag to move · right-click for settings";
}

function fmtPct(v){ return v==null ? "  -%" : String(Math.round(Math.max(0,Math.min(100,v)))).padStart(3," ")+"%"; }
function fmtTemp(v){ return v==null ? "  -°" : String(Math.round(v)).padStart(3," ")+"°"; }
function fmtRate(b){
  if(b==null) return "-";
  if(b<1024) return Math.round(b)+"B";
  if(b<1048576) return Math.round(b/1024)+"K";
  const m=b/1048576;
  if(m<1024) return (m<10?m.toFixed(1):Math.round(m))+"M";
  return (m/1024).toFixed(1)+"G";
}
function render(r){
  const sep = settings.lines>=2 ? "<br>" : "  ";
  $("nums").innerHTML =
    `CPU <b>${fmtPct(r.cpu_pct)}</b> ${fmtTemp(r.cpu_temp_c)}  MEM <b>${fmtPct(r.mem_pct)}</b>  DISK <b>${fmtPct(r.disk_pct)}</b>${sep}GPU <b>${fmtPct(r.gpu_pct)}</b> ${fmtTemp(r.gpu_temp_c)}  ↓${fmtRate(r.lan_down_bps)} ↑${fmtRate(r.lan_up_bps)}`;
}

async function call(cmd,args){ return invoke(cmd,args); }

async function poll(){
  if(DEMO){
    const t=Date.now()/1000;
    render({cpu_pct:12+8*Math.sin(t),mem_pct:43,disk_pct:61,gpu_pct:30,gpu_temp_c:65,
            cpu_temp_c:57,lan_down_bps:3.4*1048576,lan_up_bps:122880});
    return;
  }
  try{
    render(await call("get_reading"));
    if(readFailures >= 3){ setWarn(false); setMsg(dict().recovered, "ok"); }
    readFailures = 0;
  }catch(e){
    /* keep last numbers, but do not fail silently */
    readFailures++;
    if(readFailures === 3){
      setWarn(true, dict().readFailed);
      setMsg(dict().readFailed + ": " + String(e), "err");
    }
  }
}
function restartTimer(){
  if(timer) clearInterval(timer);
  poll();
  timer=setInterval(poll, settings.interval_ms);
}
function applyLook(){
  document.documentElement.dataset.theme = settings.theme;
  document.body.classList.toggle("two", settings.lines>=2);
  $("nums").style.fontSize = settings.font_px+"px";
  $("strip").style.opacity = settings.opacity;
  const dict = I18N[settings.lang] || I18N.en;
  document.querySelectorAll("[data-i18n]").forEach(el=>{ el.textContent = dict[el.dataset.i18n] || el.textContent; });
}
function fillPanel(){
  for(const k of ["always_on_top","click_through","autostart"]) $(k).checked = !!settings[k];
  $("lines").value = String(settings.lines);
  $("font_px").value = settings.font_px;
  $("opacity").value = settings.opacity;
  $("interval_ms").value = settings.interval_ms;
  $("disk_path").value = settings.disk_path;
  $("theme").value = settings.theme;
  $("lang").value = settings.lang;
}
async function setExpanded(on){
  expanded = on;
  $("panel").hidden = !on;
  if(on) fillPanel();
  // Opening settings makes the backend drop click-through (see
  // apply_window in Rust), so the panel is always clickable.
  if(!DEMO){ try{ await call("set_expanded",{expanded:on}); }
    catch(e){ setMsg("❌ " + String(e), "err"); } }
}

// ---------- dragging (v2 fix) ----------
// v1 put data-tauri-drag-region on the strip, but that attribute only
// applies to the exact element clicked: the <b> number elements created by
// render() and the version span did not have it, so pressing on the
// numbers (most of the strip) never dragged. The capability also lacked
// core:window:allow-start-dragging, so even a correct press was denied.
// Now: #nums/#ver have pointer-events:none, and any left-button press on
// the strip except buttons/settings controls calls startDragging()
// explicitly (JS API first, Rust command as fallback).
async function startDrag(){
  if(DEMO) return;
  const win = window.__TAURI__?.window?.getCurrentWindow?.()
           || window.__TAURI__?.webviewWindow?.getCurrentWebviewWindow?.();
  if(win?.startDragging){
    try{ await win.startDragging(); return; }catch(e){ /* fall through */ }
  }
  try{ await call("start_drag"); }catch(e){ /* nothing else to try */ }
}
function isInteractive(el){
  return !!el?.closest?.("button,input,select,textarea,a,label,#panel");
}
document.addEventListener("mousedown",(e)=>{
  if(e.button!==0) return;                    // left button only
  if(isInteractive(e.target)) return;         // gear / settings controls
  if(!e.target.closest?.("#strip")) return;   // strip only, not the panel
  // Leave the outer 4px for window-edge resizing.
  const bottomEdge = !expanded && e.clientY > window.innerHeight - 4;
  if(e.clientX<4 || e.clientY<4 || e.clientX>window.innerWidth-4 || bottomEdge) return;
  e.preventDefault();                         // no text selection / image drag
  startDrag();
});
document.addEventListener("dragstart",(e)=>e.preventDefault());
document.addEventListener("selectstart",(e)=>{
  if(!e.target.closest?.("input,textarea")) e.preventDefault();
});
// After a drag the WM may swallow mouseup; the backend also saves the
// position from Moved events (throttled + trailing save). This is a belt
// on top of those suspenders.
document.addEventListener("mouseup",()=>{
  if(!DEMO){ call("save_position").catch(()=>{}); }
});
document.addEventListener("contextmenu",(e)=>{
  if(e.target.closest?.("#panel")) return;    // keep the panel usable
  e.preventDefault();
  setExpanded(!expanded);
});
document.addEventListener("keydown",(e)=>{
  if(e.key==="Escape" && expanded) setExpanded(false);
  if((e.ctrlKey||e.metaKey) && e.key===",") setExpanded(!expanded);
});

async function init(){
  const sel=$("theme");
  for(const t of THEMES){ const o=document.createElement("option"); o.value=t; o.textContent=t; sel.appendChild(o); }
  if(!DEMO){
    try{ settings = await call("get_settings"); }
    catch(e){ setWarn(true, dict().settingsFailed + String(e));
      setMsg(dict().settingsFailed + String(e), "err"); }
    // Tray icon escape hatches: tray click / menu opens settings even
    // while click-through is on; tray toggle syncs the checkbox here.
    try{
      const listen = window.__TAURI__?.event?.listen;
      if(listen){
        await listen("open-settings",()=>setExpanded(true));
        await listen("settings-changed",(ev)=>{
          if(ev?.payload){ settings = ev.payload; applyLook(); if(expanded) fillPanel(); }
        });
      }
    }catch(e){}
  }
  applyLook();
  fillPanel();
  restartTimer();
  $("gear").addEventListener("click",(e)=>{ e.stopPropagation(); setExpanded(!expanded); });
  $("close").addEventListener("click",()=>setExpanded(false));
  $("quit").addEventListener("click",async()=>{
    setMsg(dict().quitting, "working");
    if(DEMO){ setMsg(dict().quitting, "working"); return; }
    try{ await call("quit_app"); }
    catch(e){ setMsg(dict().quitFailed + String(e), "err"); }
  });
  $("resetpos").addEventListener("click",async()=>{
    setMsg(dict().resetting, "working");
    if(DEMO){ setMsg(dict().resetDone, "ok"); return; }
    try{ await call("reset_position"); setMsg(dict().resetDone, "ok"); }
    catch(e){ setMsg(dict().resetFailed + String(e), "err"); }
  });
  $("save").addEventListener("click",async()=>{
    settings = {...settings,
      always_on_top:$("always_on_top").checked,
      click_through:$("click_through").checked,
      autostart:$("autostart").checked,
      lines:parseInt($("lines").value,10),
      font_px:parseInt($("font_px").value,10)||11,
      opacity:parseFloat($("opacity").value),
      interval_ms:parseInt($("interval_ms").value,10)||1000,
      disk_path:$("disk_path").value||"/",
      theme:$("theme").value,
      lang:$("lang").value,
      width:Math.round(window.innerWidth)||settings.width,
    };
    setMsg(dict().saving, "working");
    $("save").disabled = true;
    if(!DEMO){
      try{ settings = await call("save_settings",{settings,expanded:true}); }
      catch(e){ $("save").disabled = false; setMsg(dict().saveFailed + String(e), "err"); return; }
    }
    $("save").disabled = false;
    applyLook(); restartTimer();
    setMsg(dict().saved, "ok");
  });
  if(DEMO && location.hash.includes("settings")) setExpanded(true);
}
init();
