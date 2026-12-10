/* Session analysis (?view=sess): a timeline to any zoom (seconds to days), the sessions of the
   selected period, and one session followed from its start to its end, item by item (each
   statement, idle and idle-in-transaction stretch), with replay and the plans of long statements.
   Data: /api/sessions/{timeline,list,track} and /api/plans/session. Loaded before app.js, whose
   helpers ($, L, esc, note, curInst, …) it uses only at run time. */
// app.js keeps its consts in a block and hands them over here (its plain functions, e.g.
// note, are global already; async ones are not).
let $,esc,curInst,SVCTX;
const SVC={cpu:'--ok',io:'#3b82f6',lock:'--crit',lwlock:'#f59e0b',ipc:'#8b5cf6',client:'#06b6d4',pin:'#ec4899',buffer_pin:'#ec4899',wal:'#f97316',sync_rep:'#a855f7',timeout:'#94a3b8',activity:'#94a3b8',other:'#64748b',itx:'#eab308',idle:'--line'};
const SVORD=['cpu','io','lwlock','lock','wal','sync_rep','ipc','client','pin','buffer_pin','timeout','activity','other','itx'];
const SVSTRIP={i:'idle',t:'itx',c:'cpu',o:'io',l:'lock',w:'lwlock',p:'ipc',n:'client',x:'other'};
const SV={open:false,view:{a:0,b:0},sel:{a:0,b:0},ph:0,playing:false,speed:1,follow:false,off:0,now:0,oldest:0,pro:false,sample:250,
 tl:null,tlKey:'',list:null,listKey:'',sort:'act',filter:'',bg:false,track:null,tv:{a:0,b:0},items:[],cur:-1,plans:{},pv:'e',colors:{}};
const svNow=()=>Date.now()-SV.off;
const p3=(n,w)=>String(n).padStart(w||2,'0');
function svTime(ms,unit){const d=new Date(ms),hm=`${p3(d.getHours())}:${p3(d.getMinutes())}`;if(unit>=86400e3)return `${d.getMonth()+1}/${d.getDate()}`;if(unit>=60e3)return unit>=3600e3&&(d.getHours()===0&&d.getMinutes()===0)?`${d.getMonth()+1}/${d.getDate()}`:hm;const s=`${hm}:${p3(d.getSeconds())}`;return unit>=1000?s:`${s}.${p3(d.getMilliseconds(),3)}`}
function svFull(ms){const d=new Date(ms);return `${d.getMonth()+1}/${d.getDate()} ${p3(d.getHours())}:${p3(d.getMinutes())}:${p3(d.getSeconds())}.${p3(d.getMilliseconds(),3)}`}
function svDur(ms){ms=Math.max(0,ms);if(ms<1000)return Math.round(ms)+'ms';const s=ms/1000;if(s<60)return s.toFixed(s<10?2:1)+L('web.sv_s');const m=Math.floor(s/60);if(m<60)return `${m}${L('web.sv_m')} ${Math.round(s%60)}${L('web.sv_s')}`;const h=Math.floor(m/60);return h<48?`${h}${L('web.sv_h')} ${m%60}${L('web.sv_m')}`:`${Math.floor(h/24)}${L('web.sv_d')} ${h%24}${L('web.sv_h')}`}
function svDtl(ms){const d=new Date(ms);return `${d.getFullYear()}-${p3(d.getMonth()+1)}-${p3(d.getDate())}T${p3(d.getHours())}:${p3(d.getMinutes())}:${p3(d.getSeconds())}.${p3(d.getMilliseconds(),3)}`}
const svProbe=document.createElement('i');svProbe.style.display='none';
function svCol(k){if(SV.colors[k])return SV.colors[k];const v=SVC[k]||'#94a3b8';svProbe.style.color=v.startsWith('--')?`var(${v})`:v;return SV.colors[k]=getComputedStyle(svProbe).color}
function svVar(n){svProbe.style.color=`var(${n})`;return getComputedStyle(svProbe).color}
const svName=c=>L('web.sv_c_'+c)||c;
const svInst=()=>curInst()||'';
const svQ=o=>Object.entries(Object.assign({instance:svInst()},o)).map(([k,v])=>`${k}=${encodeURIComponent(v)}`).join('&');
async function svGet(path,o){const r=await fetch(`${path}?${svQ(o)}`,{cache:'no-store'}).catch(()=>null);if(!r)return{error:L('web.el_9')};if(r.status===401){location.href='/login.html';return{error:'401'}}const j=await r.json().catch(()=>({}));if(!r.ok)return{error:j.error||String(r.status)};return j}

/* ---------- open / close: the session view takes the map's place; header, panel and status stay ---------- */
function svInit(ctx){({$,esc,curInst}=ctx);SVCTX=ctx;document.body.appendChild(svProbe);
 // the Sessions tab's buttons: open the view, or follow one session from the moment shown
 document.addEventListener('click',e=>{const o=e.target.closest('[data-svopen]');if(!o)return;const pid=+o.dataset.svfollow||0;svOpen(pid?{pid,at:SVCTX.at()}:{})});
 const p=new URLSearchParams(location.search);if(p.get('view')==='sess'){const pid=+p.get('pid')||0,at=+p.get('at')||0,a=+p.get('sa')||0,b=+p.get('sb')||0;setTimeout(()=>svOpen(pid&&at?{pid,at}:a&&b?{a,b}:{}),0)}}
function svBuild(){const sv=$('sv');if(sv.dataset.built)return;sv.dataset.built='1';
 sv.innerHTML=`<div class="svbar"><h2>${L('web.sv_title')} <small class="muted" id="svInst"></small></h2>
  <div class="seg" id="svPre">${[[60e3,'1m'],[300e3,'5m'],[900e3,'15m'],[3600e3,'1h'],[6*3600e3,'6h'],[24*3600e3,'24h'],[7*86400e3,'7d']].map(([v,k])=>`<button class="btn" data-svpre="${v}">${L('web.sv_p_'+k)}</button>`).join('')}</div>
  <span class="svin"><input type="datetime-local" step="0.001" id="svF"> ~ <input type="datetime-local" step="0.001" id="svT"><button class="btn" data-svapply="1">${L('web.ov_apply')}</button></span>
  <button class="btn" data-svnow="1" id="svNowB">${L('web.sv_now')}</button>
  <button class="btn" data-svclose="1" id="svMap">${L('web.sv_tomap')}</button></div>
 <div class="svtl" id="svTlBox"><canvas id="svTl"></canvas><div class="svres muted" id="svRes"></div></div>
 <div class="svtr"><button class="ib" data-svstep="-1" title="${L('web.sv_prev')} (↑)">⏮</button><button class="ib" id="svPlay" title="${L('web.sv_play')} (Space)">▶</button><button class="ib" data-svstep="1" title="${L('web.sv_next')} (↓)">⏭</button>
  <select id="svSpd">${[0.25,0.5,1,2,5,10,30,60].map(v=>`<option value="${v}"${v===1?' selected':''}>${v}×</option>`).join('')}</select>
  <b class="svph" id="svPh"></b><input type="datetime-local" step="0.001" id="svAt" title="${L('web.sv_goto')}">
  <span class="muted" id="svSel"></span><span class="svkeys muted">${L('web.sv_keys')}</span></div>
 <div class="svmain" id="svMain"><section class="svlist"><div class="svlh"><input id="svFil" placeholder="${L('web.sv_filter')}"><label><input type="checkbox" id="svBg"> ${L('web.sv_bg')}</label><span class="muted" id="svCnt"></span></div><div class="svtab" id="svList"></div></section>
  <section class="svdet" id="svDet"><p class="muted">${L('web.sv_pick')}</p></section></div>`;
 svWire();addEventListener('resize',()=>{if(SV.open){svDraw();svDrawTrack()}});
 setInterval(()=>{if(!SV.open||!SV.follow)return;const n=svNow(),w=SV.view.b-SV.view.a,sw=SV.sel.b-SV.sel.a;SV.view={a:n-w+2e3,b:n+2e3};SV.sel={a:n-sw,b:n};svInputs();svLoadTl(true);svLoadList(true);if(SV.track&&SV.track.alive)svLoadTrack(SV.track.pid,SV.ph,true)},3000);
 requestAnimationFrame(svFrame)}
/* opts: {pid, at} follows that session from the moment `at` (database clock, ms). */
async function svOpen(opts){opts=opts||{};svBuild();SV.open=true;document.body.classList.add('svm');if(typeof layHandles==='function')layHandles();
 const u=new URL(location.href);u.searchParams.set('view','sess');u.searchParams.delete('sa');u.searchParams.delete('sb');if(opts.pid){u.searchParams.set('pid',opts.pid);u.searchParams.set('at',Math.round(opts.at))}history.replaceState(null,'',u);
 const t0=await svGet('/api/sessions/timeline',{from:Date.now()-60e3,to:Date.now(),n:10});
 if(!t0.error){SV.off=Date.now()-t0.now_ms;SV.pro=!!t0.pro;SV.oldest=t0.oldest_ms;SV.sample=t0.sample_ms}
 $('svInst').textContent=`${svInst()||''} · ${SV.pro?L('web.sv_pro_note'):L('web.sv_free_note',{v:Math.round(histSecs()/60)})}`;
 document.querySelectorAll('[data-svpre]').forEach(b=>b.disabled=!SV.pro&&+b.dataset.svpre>histSecs()*1e3);
 const n=svNow();
 if(opts.pid){const at=Math.min(n,opts.at||n),span=SV.pro?900e3:histSecs()*1e3;SV.view={a:Math.max(n-span,at-span*.7),b:Math.min(n+2e3,at+span*.3)};if(SV.view.b-SV.view.a<span)SV.view.a=SV.view.b-span;
  SV.sel={a:Math.max(SV.view.a,at-150e3),b:Math.min(n,Math.max(at+150e3,at+1e3))};SV.ph=at;SV.follow=false;SV.tlKey='';SV.listKey='';svInputs();svLoadTl(true);svLoadList(true);await svLoadTrack(opts.pid,at);svSeek(at)}
 else if(opts.a!=null&&opts.b!=null){const b=Math.min(n,opts.b),a=Math.min(opts.a,b-1e3),w=Math.max(b-a,30e3),lo=SV.pro?-Infinity:n-histSecs()*1e3;
  SV.view={a:Math.max(lo,a-w*.5),b:Math.min(n+2e3,b+w*.5)};SV.sel={a:Math.max(lo,a),b};SV.ph=SV.sel.a;SV.follow=false;SV.tlKey='';SV.listKey='';svInputs();svLoadTl(true);svLoadList(true)}
 else if(!SV.view.b||SV.follow){const span=SV.pro?900e3:histSecs()*1e3;SV.view={a:n-span,b:n+2e3};SV.sel={a:n-Math.min(span,histSecs()*1e3),b:n};SV.ph=n-30e3;SV.follow=true;SV.tlKey='';SV.listKey='';svInputs();svLoadTl(true);svLoadList(true)}
 else{svInputs();svDraw();svDrawTrack()}
 SVCTX.layout()}
function svClose(){if(!SV.open)return;SV.open=false;SV.playing=false;svPlayUi();document.body.classList.remove('svm');const u=new URL(location.href);['view','pid','at'].forEach(k=>u.searchParams.delete(k));history.replaceState(null,'',u);SVCTX.layout()}

/* ---------- data ---------- */
let svTlT=0,svLsT=0;
function svLoadTl(now){clearTimeout(svTlT);svTlT=setTimeout(async()=>{const c=$('svTl'),w=Math.max(100,Math.round((c.clientWidth||800)/2)),a=Math.round(SV.view.a),b=Math.round(SV.view.b),key=`${a}|${b}|${w}|${SV.bg}`;if(key===SV.tlKey)return;SV.tlKey=key;
 const d=await svGet('/api/sessions/timeline',{from:a,to:b,n:w,bg:SV.bg?1:0});if(SV.tlKey!==key)return;if(d.error){note(d.error,'error');return}SV.tl=d;SV.oldest=d.oldest_ms;svDraw()},now?0:200)}
function svLoadList(now){clearTimeout(svLsT);svLsT=setTimeout(async()=>{const a=Math.round(SV.sel.a),b=Math.round(SV.sel.b),key=`${a}|${b}|${SV.bg}`;if(key===SV.listKey)return;SV.listKey=key;$('svCnt').textContent=L('web.out_13');
 const d=await svGet('/api/sessions/list',{from:a,to:b,bg:SV.bg?1:0});if(SV.listKey!==key)return;if(d.error){$('svList').innerHTML=`<p class="muted">${esc(d.error)}</p>`;$('svCnt').textContent='';return}SV.list=d;svRenderList()},now?0:300)}
async function svLoadTrack(pid,at,quiet){const d=await svGet('/api/sessions/track',{pid,at:Math.round(at)});if(d.error){if(!quiet)note(d.error,'error');return}
 const keepView=quiet&&SV.track&&SV.track.pid===pid&&SV.track.start_ms===d.start_ms;SV.track=d;SV.items=svItems(d);
 if(!keepView){const pad=Math.max(500,(d.end_ms-d.start_ms)*.02);SV.tv={a:d.start_ms-pad,b:d.end_ms+pad};if(SV.ph<d.start_ms||SV.ph>d.end_ms)SV.ph=Math.max(d.start_ms,Math.min(d.end_ms,at))}
 SV.cur=-1;svCurItem(true);svRenderDet();svRenderList()}

/* Items: each statement (active, one text), and each idle / idle-in-transaction stretch; a long
   statement (with a plan) that starts inside an item splits it there. */
function svItems(t){const out=[];let c=null;
 const starts=new Set((t.runs||[]).map(r=>r.start_ms));
 for(const s of t.segs){const[a,b,cls,ev,node,act,itx,blk,qi]=s,kind=act?'q':itx?'itx':'idle',key=kind==='q'?'q'+qi:kind;
  let split=!c||c.key!==key;if(!split&&kind==='q')for(const st of starts)if(st>c.a+300&&st>=a-SV.sample&&st<=a+SV.sample){split=true;break}
  if(split){c={key,kind,qi,a,b,segs:[],w:{},ev:{},blk:new Set()};out.push(c)}else c.b=b;
  c.segs.push(s);c.w[cls]=(c.w[cls]||0)+(b-a);if(act&&ev)c.ev[ev]=(c.ev[ev]||0)+(b-a);(blk||[]).forEach(p=>c.blk.add(p))}
 out.forEach(i=>{i.run=(t.runs||[]).find(r=>r.start_ms<i.b&&r.end_ms>i.a)||null});return out}
function svItemAt(ms){const it=SV.items;let lo=0,hi=it.length-1;while(lo<=hi){const m=(lo+hi)>>1;if(it[m].b<=ms)lo=m+1;else if(it[m].a>ms)hi=m-1;else return m}return -1}
function svCurItem(force){const i=svItemAt(SV.ph);if(i!==SV.cur||force){SV.cur=i;svRenderItems();svRenderItem()}}

/* ---------- timeline drawing ---------- */
const SVTICK=[100,250,500,1e3,2e3,5e3,10e3,15e3,30e3,60e3,120e3,300e3,600e3,900e3,1800e3,3600e3,7200e3,10800e3,21600e3,43200e3,86400e3,172800e3,604800e3];
function svCanvas(c,h){const r=window.devicePixelRatio||1,w=c.clientWidth;if(c.width!==Math.round(w*r)||c.height!==Math.round(h*r)){c.width=Math.round(w*r);c.height=Math.round(h*r)}const x=c.getContext('2d');x.setTransform(r,0,0,r,0,0);x.clearRect(0,0,w,h);return[x,w]}
function svAxis(x,w,h,r,y){const span=r.b-r.a,unit=SVTICK.find(u=>u/span*w>=80)||SVTICK[SVTICK.length-1];x.fillStyle=svVar('--mute');x.strokeStyle=svVar('--line');x.font='11px system-ui';x.textBaseline='top';
 const off=new Date().getTimezoneOffset()*60e3,start=Math.ceil((r.a-(unit>=3600e3?-off:0))/unit)*unit+(unit>=3600e3?-off:0);
 for(let t=start;t<=r.b;t+=unit){const px=(t-r.a)/span*w;x.beginPath();x.moveTo(px+.5,y-4);x.lineTo(px+.5,y);x.stroke();x.fillText(svTime(t,unit),px+3,y+1)}}
function svDraw(){const c=$('svTl');if(!c)return;const H=150,[x,w]=svCanvas(c,H),r=SV.view,span=r.b-r.a,X=t=>(t-r.a)/span*w,top=16,bot=H-18,lane=bot-top;
 // no session detail before the oldest kept time
 if(SV.oldest>r.a){x.fillStyle=svVar('--surface2');x.fillRect(0,top,Math.max(0,X(SV.oldest)),lane)}
 const d=SV.tl;if(d&&d.ts&&d.ts.length){const n=d.ts.length,step=d.step_ms||(n>1?d.ts[1]-d.ts[0]:span/n),keys=SVORD.filter(k=>d.series[k]).concat(Object.keys(d.series).filter(k=>!SVORD.includes(k)));
  let mx=1;for(let i=0;i<n;i++){let s=0;keys.forEach(k=>s+=d.series[k][i]||0);mx=Math.max(mx,s)}mx*=1.15;
  const base=new Float32Array(n);keys.forEach(k=>{x.fillStyle=svCol(k);x.globalAlpha=k==='itx'?.45:.85;const v=d.series[k];
   for(let i=0;i<n;i++){const y=v[i]||0;if(y<=0)continue;const px=X(d.ts[i]),pw=Math.max(1,X(d.ts[i]+step)-px),y0=bot-base[i]/mx*lane,hh=y/mx*lane;x.fillRect(px,y0-hh,pw+.3,hh);base[i]+=y}});x.globalAlpha=1;
  x.fillStyle=svVar('--mute');x.font='11px system-ui';x.textBaseline='top';x.fillText(L('web.sv_ymax',{v:(mx/1.15).toFixed(mx<3?1:0)}),4,top+2);
  (d.runs||[]).forEach(([p,a,b])=>{x.fillStyle=svCol('ipc');x.fillRect(X(a),top,Math.max(2,X(b)-X(a)),3)});
  (d.incidents||[]).forEach(i=>{const a=X(i.start_ms),b=Math.max(a+3,X(i.end_ms));x.fillStyle=svVar('--crit');x.globalAlpha=.85;x.fillRect(a,2,b-a,10);x.globalAlpha=1;if(b-a>60){x.fillStyle='#fff';x.font='10px system-ui';x.fillText(i.label,a+3,2,b-a-6)}});
  $('svRes').textContent=d.res==='rollup'?L('web.sv_res_roll'):L('web.sv_res_seg',{v:svDur(d.step_ms),s:d.sample_ms})+(d.partial?' · '+L('web.sv_partial'):'')}
 x.strokeStyle=svVar('--line');x.beginPath();x.moveTo(0,bot+.5);x.lineTo(w,bot+.5);x.stroke();svAxis(x,w,H,r,bot+2);
 // selection
 const sa=X(SV.sel.a),sb=X(SV.sel.b);x.fillStyle=svVar('--sel');x.globalAlpha=.10;x.fillRect(sa,top,sb-sa,lane);x.globalAlpha=1;x.strokeStyle=svVar('--sel');x.lineWidth=1.5;x.strokeRect(sa,top+.5,sb-sa,lane-1);x.lineWidth=1;
 // the followed session's span
 if(SV.track){const a=X(SV.track.start_ms),b=X(SV.track.end_ms);x.fillStyle=svVar('--sel');x.fillRect(a,bot-4,Math.max(2,b-a),4)}
 const nx=X(svNow());if(nx>=0&&nx<=w){x.strokeStyle=svVar('--faint');x.setLineDash([2,3]);x.beginPath();x.moveTo(nx,top);x.lineTo(nx,bot);x.stroke();x.setLineDash([])}
 svPlayhead(x,X(SV.ph),top,bot)}
function svPlayhead(x,px,top,bot){x.strokeStyle=svVar('--ink');x.lineWidth=1.5;x.beginPath();x.moveTo(px,top-2);x.lineTo(px,bot);x.stroke();x.lineWidth=1;x.fillStyle=svVar('--ink');x.beginPath();x.moveTo(px-5,top-6);x.lineTo(px+5,top-6);x.lineTo(px,top);x.fill()}
function svDrawTrack(){const c=$('svTk'),t=SV.track;if(!c||!t)return;const H=104,[x,w]=svCanvas(c,H),r=SV.tv,span=r.b-r.a,X=v=>(v-r.a)/span*w;
 const L1=4,L2=34,L3=58,L4=70,ax=H-16;
 x.fillStyle=svVar('--surface2');x.fillRect(X(t.start_ms),L1,X(t.end_ms)-X(t.start_ms),26);
 for(const s of t.segs){const a=X(s[0]),b=X(s[1]);if(b<0||a>w)continue;x.fillStyle=svCol(s[2]);x.globalAlpha=s[2]==='idle'?1:.9;x.fillRect(a,s[2]==='idle'?L1+18:L1,Math.max(.6,b-a),s[2]==='idle'?8:26)}x.globalAlpha=1;
 SV.items.forEach((it,i)=>{if(it.kind!=='q')return;const a=X(it.a),b=X(it.b);if(b<0||a>w)return;x.fillStyle=i===SV.cur?svVar('--sel'):svVar(i%2?'--faint':'--mute');x.fillRect(a,L2,Math.max(1,b-a-.5),18);
  if(b-a>40){x.fillStyle=svVar('--bg');x.font='10px ui-monospace,monospace';x.textBaseline='middle';x.fillText((t.texts[it.qi]||'').slice(0,80),a+3,L2+9,b-a-6)}});
 (t.runs||[]).forEach(rn=>{x.fillStyle=svCol('ipc');x.fillRect(X(rn.start_ms),L3,Math.max(2,X(rn.end_ms)-X(rn.start_ms)),8)});
 (t.blocked||[]).forEach(([a,b])=>{x.fillStyle=svVar('--crit');x.globalAlpha=.6;x.fillRect(X(a),L4,Math.max(1,X(b)-X(a)),8)});x.globalAlpha=1;
 x.fillStyle=svVar('--mute');x.font='10px system-ui';x.textBaseline='top';
 svAxis(x,w,H,r,ax);svPlayhead(x,X(SV.ph),L1+4,L4+8)}

/* ---------- interaction (shared by both timelines) ---------- */
function svZoomable(c,get,set,opt){let drag=null;
 c.addEventListener('wheel',e=>{e.preventDefault();const r=get(),rc=c.getBoundingClientRect(),f=(e.clientX-rc.left)/rc.width,t=r.a+f*(r.b-r.a);
  if(e.shiftKey||Math.abs(e.deltaX)>Math.abs(e.deltaY)){const d=(e.deltaX||e.deltaY)/rc.width*(r.b-r.a);set({a:r.a+d,b:r.b+d});return}
  const k=Math.pow(1.0015,e.deltaY),span=Math.max(opt.min,Math.min(opt.max,(r.b-r.a)*k));set({a:t-f*span,b:t-f*span+span})},{passive:false});
 c.addEventListener('pointerdown',e=>{const r=get(),rc=c.getBoundingClientRect(),f=(e.clientX-rc.left)/rc.width,t=r.a+f*(r.b-r.a);
  drag={x:e.clientX,r,t,moved:false,sel:opt.select&&(e.shiftKey||e.clientY-rc.top>rc.height-24)};c.setPointerCapture(e.pointerId)});
 c.addEventListener('pointermove',e=>{if(!drag)return;const rc=c.getBoundingClientRect(),dx=e.clientX-drag.x;if(Math.abs(dx)>3)drag.moved=true;if(!drag.moved)return;
  const r=drag.r,t=r.a+(e.clientX-rc.left)/rc.width*(r.b-r.a);if(drag.sel){opt.select({a:Math.min(drag.t,t),b:Math.max(drag.t,t)},false)}else{const d=-dx/rc.width*(r.b-r.a);set({a:r.a+d,b:r.b+d})}});
 c.addEventListener('pointerup',e=>{if(!drag)return;const d=drag;drag=null;if(d.sel&&d.moved){const rc=c.getBoundingClientRect(),r=d.r,t=r.a+(e.clientX-rc.left)/rc.width*(r.b-r.a);opt.select({a:Math.min(d.t,t),b:Math.max(d.t,t)},true);return}if(!d.moved)opt.click(d.t)})}
function svSetView(v){const n=svNow(),span=v.b-v.a;if(v.b>n+span*.2+5e3){v={a:n+span*.2+5e3-span,b:n+span*.2+5e3}}SV.view=v;SV.follow=false;svDraw();svLoadTl()}
function svSetSel(s,done){if(s.b-s.a<200)return;SV.sel=s;SV.follow=false;svInputs();svDraw();if(done)svLoadList()}
function svSeek(ms,user){SV.ph=ms;if(user){SV.follow=false}const r=SV.view,w=r.b-r.a;if(ms<r.a||ms>r.b){SV.view={a:ms-w*.3,b:ms+w*.7};svLoadTl()}
 if(SV.track){const tv=SV.tv,tw=tv.b-tv.a;if(ms<tv.a||ms>tv.b)SV.tv={a:ms-tw*.3,b:ms+tw*.7}}svCurItem();svDraw();svDrawTrack();svInputs(true)}
function svWire(){
 svZoomable($('svTl'),()=>SV.view,svSetView,{min:2e3,max:SV.pro?30*86400e3:histSecs()*1e3+30e3,select:svSetSel,click:t=>svSeek(t,true)});
 document.addEventListener('click',e=>{const b=e.target.closest('[data-svclose],[data-svpre],[data-svapply],[data-svnow],[data-svstep],[data-svpid],[data-svitem],[data-svsort],[data-svpv],[data-svgo],[data-svfit]');if(!b)return;const d=b.dataset;
  if(d.svclose){svClose();return}
  if(d.svpre){const n=svNow(),s=+d.svpre;SV.view={a:n-s,b:n+Math.max(2e3,s*.02)};SV.sel={a:n-s,b:n};SV.ph=Math.max(SV.ph,n-s);SV.follow=true;svInputs();svDraw();svLoadTl();svLoadList();return}
  if(d.svapply){const a=new Date($('svF').value).getTime()+SV.off,bb=new Date($('svT').value).getTime()+SV.off;if(!(bb>a)){note(L('web.ov_bad'),'error');return}const pad=(bb-a)*.1;SV.view={a:a-pad,b:bb+pad};svSetSel({a,b:bb},true);svLoadTl();if(SV.ph<a||SV.ph>bb)svSeek(a);return}
  if(d.svnow){const n=svNow(),w=SV.view.b-SV.view.a,sw=SV.sel.b-SV.sel.a;SV.view={a:n-w,b:n+2e3};SV.sel={a:n-sw,b:n};SV.follow=true;svSeek(n-1e3);SV.follow=true;svLoadTl();svLoadList();return}
  if(d.svstep){svStep(+d.svstep);return}
  if(d.svpid){const s=(SV.list.sessions||[]).find(x=>x.pid===+d.svpid&&x.first_ms===+d.svfirst);const at=s?Math.max(s.first_ms,Math.min(s.last_ms-1,SV.ph>=s.first_ms&&SV.ph<=s.last_ms?SV.ph:Math.max(SV.sel.a,s.first_ms))):SV.ph;svLoadTrack(+d.svpid,at);if(s&&(SV.ph<s.first_ms||SV.ph>s.last_ms))svSeek(at,true);return}
  if(d.svitem){const it=SV.items[+d.svitem];if(it){SV.playing=false;svPlayUi();svSeek(it.a+1,true)}return}
  if(d.svsort){SV.sort=d.svsort;svRenderList();return}
  if(d.svpv){SV.pv=d.svpv;svRenderItem();return}
  if(d.svfit&&SV.track){const t=SV.track,pad=Math.max(500,(t.end_ms-t.start_ms)*.02);SV.tv={a:t.start_ms-pad,b:t.end_ms+pad};svDrawTrack();return}
  if(d.svgo){svLoadTrack(+d.svgo,+d.svat);svSeek(+d.svat,true)}});
 $('svPlay').onclick=()=>{SV.playing=!SV.playing;if(SV.playing){SV.follow=false;const end=svEnd();if(SV.ph>=end-10)svSeek(SV.track?SV.track.start_ms:SV.sel.a)}svPlayUi()};
 $('svSpd').onchange=e=>SV.speed=+e.target.value;
 $('svAt').onchange=e=>{const t=new Date(e.target.value).getTime()+SV.off;if(t>0)svSeek(t,true)};
 $('svFil').oninput=e=>{SV.filter=e.target.value.toLowerCase();svRenderList()};
 $('svBg').onchange=e=>{SV.bg=e.target.checked;SV.listKey='';SV.tlKey='';svLoadList(true);svLoadTl(true)};
 new MutationObserver(()=>setTimeout(()=>{SV.colors={};svDraw();svDrawTrack()},50)).observe(document.documentElement,{attributes:true,attributeFilter:['data-theme']});
 document.addEventListener('keydown',e=>{if(!SV.open||e.metaKey||e.ctrlKey||e.target.closest('input,select,textarea'))return;
  if(e.key===' '){e.preventDefault();$('svPlay').click()}
  else if(e.key==='ArrowLeft'||e.key==='ArrowRight'){e.preventDefault();const d=(e.key==='ArrowLeft'?-1:1)*(e.altKey?100:e.shiftKey?10e3:1e3);SV.playing=false;svPlayUi();svSeek(SV.ph+d,true)}
  else if(e.key==='ArrowUp'||e.key==='ArrowDown'){e.preventDefault();svStep(e.key==='ArrowUp'?-1:1)}
  else if(e.key==='Home'&&SV.track){svSeek(SV.track.start_ms,true)}else if(e.key==='End'&&SV.track){svSeek(SV.track.end_ms-1,true)}})}
function svPlayUi(){$('svPlay').textContent=SV.playing?'⏸':'▶'}
function svEnd(){return SV.track?SV.track.end_ms:Math.min(SV.sel.b,svNow())}
function svStep(dir){SV.playing=false;svPlayUi();if(!SV.items.length){svSeek(SV.ph+dir*10e3,true);return}
 const n=SV.items.length,i=svItemAt(SV.ph);let k;
 if(i>=0)k=i+dir;else{const nx=SV.items.findIndex(it=>it.a>SV.ph);k=nx<0?n-1:dir>0?nx:nx-1}
 k=Math.max(0,Math.min(n-1,k));svSeek(SV.items[k].a+1,true)}
let svLast=0;function svFrame(ts){if(!SV.open){svLast=0;requestAnimationFrame(svFrame);return}const dt=svLast?Math.min(.25,(ts-svLast)/1000):0;svLast=ts;
 if(SV.playing){const end=svEnd();let n=SV.ph+dt*1000*SV.speed;if(n>=end){n=end;SV.playing=false;svPlayUi()}SV.ph=n;const r=SV.view,w=r.b-r.a;if(n>r.b-w*.05){SV.view={a:n-w*.5,b:n+w*.5};svLoadTl()}
  if(SV.track){const tv=SV.tv,tw=tv.b-tv.a;if(n>tv.b-tw*.05)SV.tv={a:n-tw*.5,b:n+tw*.5}}svCurItem();svDraw();svDrawTrack();svInputs(true)}
 else if(SV.follow&&SV.tl){svDraw()}
 requestAnimationFrame(svFrame)}
function svInputs(phOnly){$('svPh').textContent=svFull(SV.ph);const at=$('svAt');if(at&&document.activeElement!==at)at.value=svDtl(SV.ph);if(phOnly)return;
 const f=$('svF'),t=$('svT');if(document.activeElement!==f)f.value=svDtl(SV.sel.a);if(document.activeElement!==t)t.value=svDtl(SV.sel.b);
 const s=SV.sel.b-SV.sel.a;$('svSel').textContent=L('web.sv_selnote',{v:svDur(s)})+(s>3*3600e3?' · '+L('web.sv_cap'):'');$('svNowB').classList.toggle('on',SV.follow)}

/* ---------- panels ---------- */
function svStrip(s){return `<span class="svst">${[...s].map(ch=>ch==='.'?'<i></i>':`<i style="background:${svCol(SVSTRIP[ch]||'other')}"></i>`).join('')}</span>`}
function svRenderList(){const d=SV.list;if(!d)return;let ls=(d.sessions||[]).filter(s=>!SV.filter||String(s.pid).includes(SV.filter)||(s.app||'').toLowerCase().includes(SV.filter)||(s.db||'').toLowerCase().includes(SV.filter)||(s.usr||'').toLowerCase().includes(SV.filter)||(s.q||'').toLowerCase().includes(SV.filter));
 const key={act:s=>-s.act_ms,itx:s=>-s.itx_ms,first:s=>s.first_ms,q:s=>-s.queries,blk:s=>-(s.blocking_ms+s.blocked_ms),pid:s=>s.pid}[SV.sort]||(s=>-s.act_ms);ls=ls.slice().sort((a,b)=>key(a)-key(b));
 $('svCnt').textContent=L('web.sv_count',{v:ls.length})+(d.partial?' · '+L('web.sv_partial'):'');
 const th=(k,l)=>`<th data-svsort="${k}" class="${SV.sort===k?'on':''}">${l}</th>`,tr=SV.track;
 $('svList').innerHTML=ls.length?`<table><thead><tr>${th('pid','PID')}<th>${L('web.sv_app')}</th><th>${L('web.sv_act_strip')}</th>${th('first',L('web.sv_start'))}${th('act',L('web.sv_act'))}${th('itx',L('web.sv_itx'))}<th>${L('web.sv_wait')}</th>${th('q',L('web.sv_q'))}${th('blk',L('web.sv_lock'))}</tr></thead><tbody>${ls.slice(0,500).map(s=>`<tr data-svpid="${s.pid}" data-svfirst="${s.first_ms}" class="${tr&&tr.pid===s.pid&&tr.start_ms<=s.last_ms&&tr.end_ms>=s.first_ms?'on':''}" title="${esc(s.q||'')}">
  <td><b>${s.pid}</b>${s.alive?' <i class="svlive"></i>':''}</td><td>${esc(s.app||s.kind)}${s.db?`<br><small class="muted">${esc(s.db)}${s.usr?' · '+esc(s.usr):''}</small>`:''}</td><td>${svStrip(s.strip)}</td><td>${svTime(s.first_ms,1)}</td><td>${svDur(s.act_ms)}</td><td>${s.itx_ms?svDur(s.itx_ms):''}</td>
  <td>${s.top_wait?`<span class="svdot" style="background:${svCol(s.top_wait)}"></span>${esc(svName(s.top_wait))}`:''}</td><td>${s.queries}${s.plans?` <span class="chip">${L('web.sv_plan_n',{v:s.plans})}</span>`:''}</td>
  <td>${s.blocking_ms?`<span class="chip crit">${L('web.sv_blocking',{v:svDur(s.blocking_ms)})}</span>`:''}${s.blocked_ms?`<span class="chip warn">${L('web.sv_blocked',{v:svDur(s.blocked_ms)})}</span>`:''}</td></tr>`).join('')}</tbody></table>${ls.length>500?`<p class="muted">${L('web.sv_more',{v:ls.length-500})}</p>`:''}`:`<p class="muted">${L('web.sv_none')}</p>`}
function svRenderDet(){const t=SV.track,el=$('svDet');if(!t){el.innerHTML=`<p class="muted">${L('web.sv_pick')}</p>`;return}
 el.innerHTML=`<div class="svdh"><h3>PID ${t.pid} <small class="muted">${esc(t.app||t.kind)}${[t.db&&'DB '+t.db,t.usr,window.SHOW_ADDR&&t.addr].filter(Boolean).map(x=>' · '+esc(x)).join('')}</small>${t.alive?` <span class="chip ok">${L('web.sv_alive')}</span>`:''}</h3>
  <span class="muted">${svFull(t.start_ms)} ~ ${t.alive?L('web.sv_now'):svFull(t.end_ms)} · ${svDur(t.end_ms-t.start_ms)} · ${L('web.sv_items',{v:SV.items.length})}${t.truncated?' · '+L('web.sv_partial'):''}</span>
  <span class="acts"><button class="btn" data-svfit="1">${L('web.sv_fit')}</button><button class="btn" id="svToMap">${L('web.sv_atmap')}</button></span></div>
  <canvas id="svTk"></canvas><div class="svlg muted">${['cpu','io','lock','lwlock','ipc','itx','idle'].map(k=>`<span><i style="background:${svCol(k)}"></i>${svName(k)}</span>`).join('')}<span><i style="background:${svCol('ipc')}"></i>${L('web.sv_lg_plan')}</span><span><i style="background:${svVar('--crit')}"></i>${L('web.sv_lg_blk')}</span></div>
  <div class="svgrid"><div class="svitems" id="svItems"></div><div class="svitem" id="svItem"></div></div>`;
 svZoomable($('svTk'),()=>SV.tv,v=>{SV.tv=v;svDrawTrack()},{min:500,max:30*86400e3,click:t=>{SV.playing=false;svPlayUi();svSeek(t,true)}});
 svDrawTrack();svRenderItems();svRenderItem()}
function svWaitBar(w,total){const ks=Object.keys(w).sort((a,b)=>w[b]-w[a]);return `<span class="svwb">${ks.map(k=>`<i style="width:${(w[k]/total*100).toFixed(1)}%;background:${svCol(k)}" title="${esc(svName(k))} ${svDur(w[k])}"></i>`).join('')}</span>`}
function svRenderItems(){const el=$('svItems');if(!el)return;const it=SV.items,t=SV.track,c=Math.max(0,SV.cur),lo=Math.max(0,c-60),hi=Math.min(it.length,lo+200);
 const kind={q:L('web.sv_k_q'),itx:L('web.sv_k_itx'),idle:L('web.sv_k_idle')};
 el.innerHTML=`${lo>0?`<p class="muted">${L('web.sv_before',{v:lo})}</p>`:''}<table><tbody>${it.slice(lo,hi).map((x,k)=>{const i=lo+k;return `<tr data-svitem="${i}" class="${i===SV.cur?'on':''} k-${x.kind}"><td class="muted">${i+1}</td><td>${svTime(x.a,1)}</td><td>${svDur(x.b-x.a)}</td><td>${kind[x.kind]}</td><td>${x.kind==='q'?svWaitBar(x.w,x.b-x.a):''}</td><td class="svqt">${x.qi!=null?esc((t.texts[x.qi]||'').slice(0,120)):''}</td><td>${x.run?`<span class="chip">${L('web.sv_plan')}</span>`:''}${x.blk.size?`<span class="chip warn">${L('web.sv_waitfor')}</span>`:''}</td></tr>`}).join('')}</tbody></table>${hi<it.length?`<p class="muted">${L('web.sv_after',{v:it.length-hi})}</p>`:''}`;
 const on=el.querySelector('tr.on');if(on){const top=on.offsetTop,h=el.clientHeight;if(top<el.scrollTop+20||top>el.scrollTop+h-40)el.scrollTop=top-h/3}
 const m=$('svToMap');if(m)m.onclick=()=>{const at=Math.round(SV.ph),pid=t.pid;svClose();SVCTX.toMap(at,pid)}}
function svRenderItem(){const el=$('svItem');if(!el)return;const t=SV.track,x=SV.items[SV.cur];
 if(!x){el.innerHTML=`<p class="muted">${SV.ph<t.start_ms?L('web.sv_before_start'):SV.ph>t.end_ms?L('web.sv_after_end'):L('web.sv_pickitem')}</p>`;return}
 const total=x.b-x.a,kind={q:L('web.sv_k_q'),itx:L('web.sv_k_itx'),idle:L('web.sv_k_idle')}[x.kind];
 const evs=Object.entries(x.ev).sort((a,b)=>b[1]-a[1]).slice(0,8),waits=Object.entries(x.w).sort((a,b)=>b[1]-a[1]);
 const others=(t.blocked||[]).filter(([a,b])=>a<x.b&&b>x.a),opids=[...new Set(others.map(o=>o[2]))];
 // what this session does at the playhead, inside the item
 const seg=x.segs.find(s=>s[0]<=SV.ph&&s[1]>SV.ph);
 el.innerHTML=`<h3>${kind} <small class="muted">#${SV.cur+1} · ${svFull(x.a)} · ${svDur(total)}</small></h3>
  ${seg?`<p class="svnow"><span class="svdot" style="background:${svCol(seg[2])}"></span>${L('web.sv_at',{v:svTime(SV.ph,1)})} <b>${esc(svName(seg[2]))}</b>${seg[3]?` <code>${esc(seg[3])}</code>`:''} <span class="muted">${L('web.sv_into',{v:svDur(SV.ph-x.a)})}</span></p>`:''}
  ${x.qi!=null?`<div class="sql">${esc(t.texts[x.qi]||'')}</div>`:''}
  ${x.kind!=='idle'&&waits.length?`<h4>${L('web.sv_time_in')}</h4>${svWaitBar(x.w,total)}<table class="svev">${waits.map(([k,v])=>`<tr><td><span class="svdot" style="background:${svCol(k)}"></span>${esc(svName(k))}</td><td>${svDur(v)}</td><td class="muted">${Math.round(v/total*100)}%</td></tr>`).join('')}</table>`:''}
  ${evs.length?`<h4>${L('web.sv_events')}</h4><table class="svev">${evs.map(([k,v])=>`<tr><td><code>${esc(k)}</code></td><td>${svDur(v)}</td></tr>`).join('')}</table>`:''}
  ${x.blk.size?`<h4>${L('web.sv_waited_for')}</h4><p>${[...x.blk].map(p=>`<button class="btn" data-svgo="${p}" data-svat="${x.a}">PID ${p}</button>`).join(' ')}</p>`:''}
  ${opids.length?`<h4>${L('web.sv_kept_waiting')}</h4><p>${opids.slice(0,20).map(p=>`<button class="btn" data-svgo="${p}" data-svat="${Math.max(x.a,others.find(o=>o[2]===p)[0])}">PID ${p}</button>`).join(' ')}</p>`:''}
  ${x.kind==='q'?svPlanHtml(x):''}`}
function svPlanHtml(x){const t=SV.track;if(!SV.pro)return '';
 if(!x.run)return `<h4>${L('web.pl_title')}</h4><p class="muted"><small>${L('web.sv_noplan',{v:svDur(x.b-x.a)})}</small></p>`;
 const key=`${t.pid}|${x.run.start_ms}`,d=SV.plans[key];
 if(d===undefined){SV.plans[key]=null;svGet('/api/plans/session',{pid:t.pid,at:x.run.start_ms+1}).then(j=>{SV.plans[key]=j;svRenderItem()})}
 if(!d)return `<h4>${L('web.pl_title')}</h4><p class="muted">${L('web.out_13')}</p>`;
 if(d.error||!d.plan)return `<h4>${L('web.pl_title')}</h4><p class="muted"><small>${esc(d.error||L('web.sv_plan_gone'))}</small></p>`;
 const p=d.plan,hasA=!!p.analyzed,v=SV.pv==='a'&&hasA?'a':'e',others=(d.others||[]).length;
 return `<div class="plan"><h4>${L('web.pl_title')} <small class="muted">${svFull(x.run.start_ms)} · ${svDur(x.run.end_ms-x.run.start_ms)}${others>1?' · '+L('web.sv_plans_of_q',{v:others}):''}</small></h4>
  <div class="seg"><button class="btn${v==='e'?' on':''}" data-svpv="e">${L('web.sv_pv_e')}</button><button class="btn${v==='a'?' on':''}" data-svpv="a"${hasA?'':' disabled'}>${L('web.sv_pv_a')}${hasA&&p.analyzed_dur_ms?` · ${svDur(p.analyzed_dur_ms)}`:''}</button></div>
  <pre class="plt">${esc(v==='a'?p.analyzed:p.text)}</pre></div>`}
