{
let VCPU=8;
let R=[{id:'cl',n:L('region.cl')},{id:'q',n:L('region.q')},{id:'c',n:L('region.c')},{id:'m',n:L('region.m')},{id:'s',n:L('region.s')},{id:'d',n:L('region.d')},{id:'b',n:L('region.b')}];
// Coverage: how a node gets its values on this server (the catalog's `coverage`).
const COV={sampled:[L('web.COV'),'#6b9bff',L('web.COV_2')],measured:[L('web.COV_3'),'#22c55e',L('web.COV_4')],totals_only:[L('web.COV_5'),'#c084fc',L('web.COV_6')],estimated:[L('web.COV_7'),'#f5a524',L('web.COV_8')],not_collected:[L('web.COV_9'),'#8a8f98',L('web.COV_10')]};
const OLDCOV={have:'sampled',samp:'sampled',hook:'totals_only',os:'estimated',view:'measured'};
let N=[
 ['cl.auth','cl',0,L('node.cl.auth.label'),L('node.cl.auth.short'),'wait',['Client:SslOpenServer','Client:GssOpenServer'],'samp',L('node.cl.auth.desc')],
 ['cl.read','cl',1,L('node.cl.read.label'),L('node.cl.read.short'),'wait',['Client:ClientRead'],'have',L('node.cl.read.desc')],
 ['cl.write','cl',2,L('node.cl.write.label'),L('node.cl.write.label'),'wait',['Client:ClientWrite'],'have',L('node.cl.write.desc')],
 ['q.plan','q',0,L('node.q.plan.label'),L('node.q.plan.short'),'hook',['planner_hook, post_parse_analyze_hook'],'hook',L('web.N')],
 ['q.exec','q',1,L('node.q.exec.label'),L('node.q.exec.short'),'wait',[L('web.N_2')],'have',L('web.N_3')],
 ['q.cpuq','q',2,L('node.q.cpuq.label'),L('node.q.cpuq.short'),'os',[L('web.N_4'),L('web.N_5')],'os',L('web.N_6')],
 ['q.par','q',3,L('node.q.par.label'),L('node.q.par.short'),'wait',['IPC:ParallelFinish','IPC:ExecuteGather','IPC:BgworkerStartup'],'have',L('web.N_7')],
 ['q.temp','q',4,L('node.q.temp.label'),L('node.q.temp.short'),'wait',['IO:BuffileRead','IO:BuffileWrite'],'have',L('web.N_8')],
 ['c.row','c',0,L('node.c.row.label'),L('node.c.row.short'),'wait',['Lock:transactionid','Lock:tuple'],'have',L('web.N_9')],
 ['c.rel','c',1,L('node.c.rel.label'),L('node.c.rel.short'),'wait',['Lock:relation','Lock:advisory'],'have',L('web.N_10')],
 ['c.lw','c',2,L('node.c.lw.label'),'LWLock','wait',['LWLock:LockManager','LWLock:ProcArray','LWLock:XidGen'],'have',L('node.c.lw.desc')],
 ['m.buf','m',0,L('node.m.buf.label'),L('node.m.buf.short'),'wait',['LWLock:BufferMapping','LWLock:BufferContent','BufferPin:BufferPin'],'samp',L('web.N_11')],
 ['m.evict','m',1,L('node.m.evict.label'),L('node.m.evict.short'),'rate',[L('web.N_12')],'view',L('node.m.evict.desc')],
 ['m.slru','m',2,L('node.m.slru.label'),'SLRU','wait',['LWLock:SubtransSLRU','LWLock:XactSLRU','LWLock:MultiXactOffsetSLRU'],'samp',L('node.m.slru.desc')],
 ['m.walbuf','m',3,L('node.m.walbuf.label'),L('node.m.walbuf.short'),'wait',['LWLock:WALInsert','LWLock:WALBufMapping'],'samp',L('node.m.walbuf.desc')],
 ['s.aio','s',0,L('node.s.aio.label'),'AIO','wait',['IO:AioIoCompletion','IO:AioIoUringSubmit'],'have',L('node.s.aio.desc')],
 ['s.read','s',1,L('node.s.read.label'),L('node.s.read.short'),'wait',['IO:DataFileRead','IO:DataFilePrefetch'],'have',L('node.s.read.desc')],
 ['s.write','s',2,L('node.s.write.label'),L('node.s.write.short'),'wait',['IO:DataFileWrite','IO:DataFileExtend','Lock:extend'],'have',L('node.s.write.desc')],
 ['s.sync','s',3,L('node.s.sync.label'),'fsync','wait',['IO:DataFileSync'],'samp',L('node.s.sync.desc')],
 ['d.wwrite','d',0,L('node.d.wwrite.label'),L('node.d.wwrite.label'),'wait',['IO:WalWrite','LWLock:WALWrite'],'samp',L('node.d.wwrite.desc')],
 ['d.wsync','d',1,L('node.d.wsync.label'),L('node.d.wsync.short'),'wait',['IO:WalSync'],'have',L('node.d.wsync.desc')],
 ['d.rep','d',2,L('node.d.rep.label'),L('node.d.rep.short'),'wait',['IPC:SyncRep'],'have',L('web.N_13')],
 ['d.arch','d',3,L('node.d.arch.label'),L('node.d.arch.short'),'rate',[L('web.N_14')],'view',L('node.d.arch.desc')],
 ['b.av','b',0,'autovacuum','autovacuum','proc',['pg_stat_progress_vacuum'],'have',L('web.N_15')],
 ['b.bgw','b',1,'bgwriter','bgwriter','proc',['pg_stat_bgwriter'],'have',L('node.b.bgw.desc')],
 ['b.ckpt','b',2,L('node.b.ckpt.label'),'checkpointer','proc',['pg_stat_checkpointer'],'have',L('node.b.ckpt.desc')],
 ['b.iow','b',3,L('node.b.iow.label'),'io worker','proc',['backend_type = io worker (PG 18)'],'have',L('node.b.iow.desc')],
 ['b.walw','b',4,L('node.b.walw.label'),'walwriter','proc',['backend_type = walwriter'],'have',L('node.b.walw.desc')],
 ['b.wsnd','b',5,L('node.b.wsnd.label'),'walsender','proc',['pg_stat_replication'],'view',L('node.b.wsnd.desc')]
].map(([id,r,row,n,s,src,ev,cov,d])=>({id,r,row,n,s,src,ev,cov:OLDCOV[cov],d,x:0,y:0,w:0,h:0,lvl:0,glow:0}));
let NI={};
let RI={};
let E=[['cl.auth','cl.read'],['cl.read','q.plan'],['q.plan','q.exec'],['q.exec','q.cpuq'],['q.exec','q.par'],['q.exec','q.temp'],['q.exec','c.row'],['q.exec','c.rel'],['q.exec','c.lw'],['q.exec','m.buf'],['q.exec','m.slru'],['q.exec','m.walbuf'],['m.buf','m.evict'],['m.buf','s.aio'],['m.buf','s.read'],['s.aio','s.read'],['m.evict','s.write'],['s.write','s.sync'],['m.walbuf','d.wwrite'],['d.wwrite','d.wsync'],['d.wsync','d.rep'],['d.wsync','d.arch'],['q.temp','s.write'],['q.exec','cl.write'],['d.rep','cl.write'],['cl.write','cl.read'],['b.av','m.buf'],['b.bgw','s.write'],['b.ckpt','s.write'],['b.ckpt','s.sync'],['b.iow','s.aio'],['b.walw','d.wwrite'],['b.wsnd','d.rep']].map(([a,b])=>({a,b,h:0,g:null}));
let adj={};
let BOARD={sections:[],nodes:[],limit:null,hidden:0},UNI=[];
function reindex(){UNI=[];N.forEach((n,i)=>{if(n.src==='user')UNI.push(i)});NI={};N.forEach((n,i)=>NI[n.id]=i);RI={};R.forEach((r,i)=>RI[r.id]=i);adj={};N.forEach(n=>adj[n.id]=[]);E=E.filter(e=>NI[e.a]!=null&&NI[e.b]!=null);E.forEach((e,i)=>{adj[e.a].push([e.b,i]);adj[e.b].push([e.a,i])});RC.clear()}
const RC=new Map();const route=(a,b)=>{const k=a+'>'+b;if(RC.has(k))return RC.get(k);const pv={[a]:null},q=[a];while(q.length){const u=q.shift();if(u===b)break;for(const [v,ei] of adj[u])if(!(v in pv)){pv[v]=[u,ei];q.push(v)}}const p=[];let u=b;while(pv[u]){p.unshift([pv[u][0],pv[u][1]]);u=pv[u][0]}RC.set(k,p);return p};
reindex();

/* Updates el to the given HTML, changing only what differs: the panels are rebuilt four times a
   second, and replacing them wholesale made buttons flicker and lose hover. Inputs the viewer
   edited keep their value (the browser keeps a dirty field's value when its attribute changes). */
function patch(el,html){if(el.__h===html)return;el.__h=html;const t=document.createElement('template');t.innerHTML=html;kids(el,t.content)}
function kids(a,b){const an=[...a.childNodes],bn=[...b.childNodes];bn.forEach((y,i)=>{const x=an[i];if(!x)a.appendChild(y);else same(x,y)});for(let i=an.length-1;i>=bn.length;i--)an[i].remove()}
/* Shows the values the HTML carries again, dropping what the viewer typed (after the server answered). */
function resetInputs(el){el.querySelectorAll('input').forEach(i=>{i.value=i.getAttribute('value')??''});el.querySelectorAll('select').forEach(x=>{const o=[...x.options].find(o=>o.hasAttribute('selected'));if(o)x.value=o.value})}
function same(x,y){if(x.nodeType!==y.nodeType||x.nodeName!==y.nodeName){x.replaceWith(y);return}
 if(x.nodeType!==1){if(x.nodeValue!==y.nodeValue)x.nodeValue=y.nodeValue;return}
 for(const at of [...x.attributes])if(!y.hasAttribute(at.name))x.removeAttribute(at.name);
 for(const at of y.attributes)if(x.getAttribute(at.name)!==at.value)x.setAttribute(at.name,at.value);
 kids(x,y)}

/* ---------- data source ----------
   demo: the scenario simulator below generates sessions (no PG_DSN, website demo).
   live: sessions come from the server's session sampler (see feed()). */
let LIVE=false;
let seed=7710;const rnd=()=>(seed=seed*16807%2147483647)/2147483647;
const u=(a,b)=>a+rnd()*(b-a),ex=m=>-Math.log(1-rnd())*m,pick=a=>a[Math.floor(rnd()*a.length)];
const CYC=150,ph=t=>(((t-100)%CYC)+CYC)%CYC;
const lockOn=t=>{const p=ph(t);return p>=40&&p<75},ioOn=t=>{const p=ph(t);return p>=92&&p<110},cpuOn=t=>{const p=ph(t);return p>=122&&p<140},lockEnd=t=>t-ph(t)+75;
const Q={'api-web':[{q:'SELECT * FROM products WHERE id = $1'},{q:'SELECT id, total FROM orders WHERE user_id = $1 ORDER BY created_at DESC LIMIT 20'},{q:'INSERT INTO page_views (user_id, path) VALUES ($1, $2)',w:1}],
 'api-order':[{q:'UPDATE orders SET status = $1 WHERE id = $2',w:1,hot:1},{q:'INSERT INTO payments (order_id, amount) VALUES ($1, $2)',w:1}],
 'report':[{q:"SELECT date_trunc('hour', created_at), sum(total) FROM orders GROUP BY 1",h:1}],
 'analytics':[{q:'SELECT user_id, count(*) FROM page_views GROUP BY 1 ORDER BY 2 DESC',h:1}]};
let S=[];const used=new Set([4412]);const np=()=>{let p;do p=4000+Math.floor(rnd()*5900);while(used.has(p));used.add(p);return p};
function demoInit(){[['api-web',16],['api-order',10],['report',3],['analytics',6]].forEach(([app,k])=>{for(let i=0;i<k;i++)S.push({pid:np(),app,kind:'c',t:-u(0,3),segs:[],cur:0})});
S.push({pid:4412,app:'batch-settle',kind:'batch',t:0,segs:[],cur:0});
[['autovacuum: orders',3120,'av'],['bgwriter',3102,'bgw'],['checkpointer',3101,'ckpt'],['io worker 0',3131,'iow'],['io worker 1',3132,'iow'],['io worker 2',3133,'iow'],['walwriter',3103,'walw'],['walsender standby-1',3140,'wsnd']].forEach(([app,pid,kind])=>S.push({pid,app,kind,t:0,segs:[],cur:0,bg:1}))}
const push=(s,n,ev,d,x)=>{s.segs.push(Object.assign({a:s.t,b:s.t+d,n,ev,act:true,q:s.q},x));s.t+=d};
const G={
 c(s){if(s.app==='analytics'&&!cpuOn(s.t)){push(s,'cl.read','Client:ClientRead',Math.min(30,((122-ph(s.t))+CYC)%CYC)+u(0,1),{act:false,idle:1});return}
  if(rnd()<.02)push(s,'cl.auth','Client:SslOpenServer',u(.003,.02));
  push(s,'cl.read','Client:ClientRead',ex(s.app==='report'?5:s.app==='analytics'?.4:2),{act:false,idle:1});
  const q=pick(Q[s.app]);s.q=q.q;push(s,'q.plan','planning (hook)',q.h?u(.01,.04):u(.001,.008));
  if(q.h){const k=3;for(let i=0;i<k;i++){if(cpuOn(s.t)){push(s,'q.exec',L('web.i'),u(.05,.2));push(s,'q.cpuq',L('web.i_2'),u(.08,.3))}else push(s,'q.exec',L('web.i'),u(.1,.35));
    if(rnd()<.5)push(s,'q.par','IPC:ParallelFinish',u(.05,.25));
    if(rnd()<.6){push(s,'m.buf','LWLock:BufferMapping',u(.002,.01));push(s,rnd()<.5?'s.aio':'s.read',rnd()<.5?'IO:AioIoCompletion':'IO:DataFileRead',ioOn(s.t)?u(.15,.5):u(.03,.15))}
    if(rnd()<.4)push(s,'q.temp',rnd()<.5?'IO:BuffileWrite':'IO:BuffileRead',u(.05,.3))}
   push(s,'cl.write','Client:ClientWrite',u(.02,.15));return}
  push(s,'q.exec',L('web.i'),u(.008,.06));
  if(rnd()<.55)push(s,'m.buf',rnd()<.7?'LWLock:BufferMapping':'LWLock:BufferContent',u(.002,.015));
  let p=.18;if(ioOn(s.t))p+=.55;if(rnd()<p)push(s,rnd()<.5?'s.aio':'s.read',rnd()<.5?'IO:AioIoCompletion':'IO:DataFileRead',ioOn(s.t)?u(.12,.6):u(.006,.04));
  if(rnd()<.04)push(s,'m.slru','LWLock:SubtransSLRU',u(.002,.02));
  if(rnd()<.08)push(s,'c.lw',rnd()<.5?'LWLock:LockManager':'LWLock:ProcArray',u(.001,.01));
  push(s,'q.exec',L('web.i'),u(.004,.04));
  if(q.w){if(q.hot&&lockOn(s.t)&&rnd()<.8)push(s,'c.row','Lock:transactionid',lockEnd(s.t)-s.t+u(.02,.5),{blk:4412});
   else if(rnd()<.05){const o=S.filter(x=>x.app==='api-order'&&x!==s);push(s,'c.row','Lock:tuple',u(.01,.15),{blk:pick(o).pid})}
   if(rnd()<.01)push(s,'c.rel','Lock:relation',u(.02,.2));
   push(s,'q.exec',L('web.i'),u(.002,.015));push(s,'m.walbuf','LWLock:WALInsert',u(.001,.006));
   if(rnd()<.25)push(s,'d.wwrite','IO:WalWrite',u(.001,.006));
   push(s,'d.wsync','IO:WalSync',ioOn(s.t)?u(.03,.15):u(.002,.012));push(s,'d.rep','IPC:SyncRep',u(.003,.015))}
  if(rnd()<.35)push(s,'cl.write','Client:ClientWrite',u(.001,.008))},
 batch(s){const p=ph(s.t);
  if(p<38||p>=76){s.q=null;push(s,'cl.read','Client:ClientRead',((38-p)+CYC)%CYC||.5,{act:false,idle:1});return}
  if(p<40){s.q='UPDATE orders SET settled = true WHERE batch_id = $1';push(s,'q.plan','planning (hook)',.01);push(s,'q.exec',L('web.i'),.35);push(s,'m.buf','LWLock:BufferMapping',.02);push(s,'s.read','IO:DataFileRead',.6);push(s,'q.exec',L('web.i'),Math.max(.05,40-ph(s.t)));return}
  if(p<75){push(s,'cl.read','Client:ClientRead',lockEnd(s.t)-s.t,{itx:1});return}
  push(s,'q.exec',L('web.i'),.01);push(s,'m.walbuf','LWLock:WALInsert',.004);push(s,'d.wsync','IO:WalSync',.01);push(s,'d.rep','IPC:SyncRep',.01);push(s,'cl.read','Client:ClientRead',.5,{act:false,idle:1})},
 av(s){s.q='autovacuum: VACUUM public.orders';push(s,'b.av','Timeout:VacuumDelay',u(.05,.3));push(s,'m.buf','LWLock:BufferMapping',u(.001,.006));push(s,'s.read','IO:DataFileRead',u(.004,.03))},
 bgw(s){push(s,'b.bgw','Activity:BgwriterMain',u(.12,.25),{act:false,idle:1});if(rnd()<(ioOn(s.t)?.8:.3))push(s,'s.write','IO:DataFileWrite',u(.002,.012))},
 ckpt(s){const p=ph(s.t);if(ioOn(s.t)){s.q='checkpoint (spread write)';if(p>=106)push(s,'s.sync','IO:DataFileSync',u(.1,.3));else push(s,'s.write','IO:DataFileWrite',u(.05,.2));push(s,'b.ckpt','Timeout:CheckpointWriteDelay',u(.01,.05))}else{s.q=null;push(s,'b.ckpt','Activity:CheckpointerMain',Math.min(.5,((92-p)+CYC)%CYC||.5),{act:false,idle:1})}},
 iow(s){if(ioOn(s.t)){push(s,'s.read','IO:DataFileRead',u(.02,.09));push(s,'b.iow','Activity:IoWorkerMain',u(.001,.01),{act:false,idle:1})}else{push(s,'b.iow','Activity:IoWorkerMain',u(.05,.4),{act:false,idle:1});if(rnd()<.3)push(s,'s.read','IO:DataFileRead',u(.002,.01))}},
 walw(s){push(s,'b.walw','Activity:WalWriterMain',u(.1,.2),{act:false,idle:1});push(s,'d.wwrite','IO:WalWrite',u(.001,.004))},
 wsnd(s){push(s,'b.wsnd','Activity:WalSenderMain',u(.02,.1),{act:false,idle:1});push(s,'b.wsnd','Client:WalSenderWriteData',u(.001,.005))}};
const extend=until=>{if(LIVE)return;S.forEach(s=>{while(s.t<until)G[s.kind](s)})};
const nz=t=>Math.sin(t*1.7)*.5+.5;
const demoRate={'m.evict':t=>300+250*nz(t)+(ioOn(t)?6200:0)+(cpuOn(t)?1400:0),'d.arch':t=>1+Math.round(nz(t*.3))+(ioOn(t)?4:0)};
// live: [t, evictions/s, archive ready] per server frame
// Per-process CPU readings from the OS (from the extension): [t, Map pid -> {cpu, wait}].
const CPUH=[];let CPUW=false;
const cpuAt=t=>{let lo=0,hi=CPUH.length-1;if(hi<0||CPUH[0][0]>t)return null;while(lo<hi){const m=(lo+hi+1)>>1;if(CPUH[m][0]<=t)lo=m;else hi=m-1}const r=CPUH[lo];return t-r[0]<=3.5?r[1]:null};
const cpuTxt=(pid,t,act)=>{const m=cpuAt(t);if(!m)return '';const p=m.get(pid);if(!p)return act?L('web.p'):'';const c=p.cpu,w=p&&p.wait!=null?p.wait:0;return `CPU ${Math.round(c)}%${w>=5?` ${L('web.c',{v:Math.round(w)})}`:''}`};
const RH=[];const rhAt=(t,k)=>{let lo=0,hi=RH.length-1;if(hi<0)return 0;if(RH[0][0]>t)return 0;while(lo<hi){const m=(lo+hi+1)>>1;if(RH[m][0]<=t)lo=m;else hi=m-1}return RH[lo][k]};
const rate={'m.evict':t=>LIVE?rhAt(t,1):demoRate['m.evict'](t),'d.arch':t=>LIVE?rhAt(t,2):demoRate['d.arch'](t)};
const fmtRate=(id,v)=>id==='m.evict'?(v>=1000?(v/1000).toFixed(1)+'k/s':Math.round(v)+'/s'):Math.round(v)+L('web.fmtRate');
const segIdx=(s,T)=>{let lo=0,hi=s.segs.length-1;while(lo<hi){const m=(lo+hi+1)>>1;if(s.segs[m].a<=T)lo=m;else hi=m-1}return lo};

/* ---------- history and incident detection ---------- */
// HS: the seconds of history the server keeps in memory (hello.history_secs), the timeline's width;
// histSecs() gives it to sess.js (app.js is one block, so its variables are its own)
function histSecs(){return HS}
let HS=300,now=300,T=300,mode='live',playing=true,speed=1,sel=null,selNode=null,tab='s',showCov=false;
const STEP=.25,HB=1200;let hist=[];
const sampleAt=t=>{const c=new Float32Array(N.length);for(const s of S){const g=s.segs[segIdx(s,t)];if(g&&g.act&&g.a<=t)c[NI[g.n]]++}for(const k in rate)c[NI[k]]=rate[k](t);
 if(LIVE){const m=CPUW&&cpuAt(t);let x;
  // Measured: the share of time each running session waited for a CPU. Otherwise: run-queue excess.
  if(m){x=0;for(const s of S){const g=s.segs[segIdx(s,t)];const p=m.get(s.pid);if(p&&p.wait&&g&&g.act&&g.a<=t&&g.n==='q.exec')x+=Math.min(1,p.wait/100)}}
  else x=Math.max(0,rhAt(t,3)-VCPU);
  x=Math.min(c[NI['q.exec']],x);c[NI['q.exec']]-=x;c[NI['q.cpuq']]+=x}
 uvals(c,t,s=>{const g=s.segs[segIdx(s,t)];return g&&g.a<=t?g:null});return c};
function rebuildHist(){hist=[];for(let t=now-HS;t<=now+1e-9;t+=STEP)hist.push({t,c:sampleAt(t)});tlDirty=true}
const GRP=[{id:'lock',n:L('web.GRP'),ns:['c.row','c.rel','c.lw']},{id:'io',n:L('web.GRP_2'),ns:['s.aio','s.read','s.write','s.sync','q.temp']},{id:'cpu',n:L('web.GRP_3'),ns:['q.cpuq']},{id:'wal',n:L('web.GRP_4'),ns:['d.wwrite','d.wsync','d.rep']},{id:'mem',n:L('web.GRP_5'),ns:['m.buf','m.slru','m.walbuf']}];
// Client sessions only: background processes, rates and user nodes (which recount sessions) stay out.
const tot=c=>{let a=0;for(let i=0;i<N.length;i++){const n=N[i];if(n.r!=='b'&&n.src!=='rate'&&n.src!=='user')a+=c[i]}return a};
const gsum=(c,g)=>g.ns.reduce((a,id)=>a+c[NI[id]],0);
let incidents=[];
// Live and stored replays: the server's incidents (judged on 10 s windows, kept).
let SINC=[];const INC_NS={cpu:['q.exec','q.cpuq'],io:['s.aio','s.read','s.write','s.sync'],wal:['d.wwrite','d.wsync','m.walbuf'],sync_rep:['d.rep'],lock:['c.row','c.rel'],lwlock:['c.lw','m.buf','m.slru','m.walbuf'],buffer_pin:['m.buf'],temp:['q.temp']};
const incOf=i=>({g:{id:i.class,n:i.label,ns:(INC_NS[i.class]||[]).filter(id=>NI[id]!=null).concat(i.class==='other'?N.filter(n=>n.auto).map(n=>n.id):[])},a:tOf(i.start_ms),b:tOf(i.end_ms??i.last_ms),pk:+i.peak_class_aas.toFixed(1),open:i.end_ms==null,srv:i});
function detect(){if(LIVE){incidents=SINC.map(incOf).filter(i=>i.b>=now-HS&&i.a<=now).sort((x,y)=>x.a-y.a);return}const out=[];let cur=null;for(const h of hist){const T0=tot(h.c);let best=null,bv=0;for(const g of GRP){const v=gsum(h.c,g);if(v>bv){bv=v;best=g}}
  const hit=best&&bv>=4&&bv/Math.max(1,T0)>=.4;if(hit&&cur&&cur.g===best&&h.t-cur.b<=1){cur.b=h.t;cur.pk=Math.max(cur.pk,bv)}else if(hit){if(cur&&cur.b-cur.a>=2)out.push(cur);cur={g:best,a:h.t,b:h.t,pk:bv}}else if(cur&&h.t-cur.b>1){if(cur.b-cur.a>=2)out.push(cur);cur=null}}
 if(cur&&cur.b-cur.a>=2)out.push(cur);incidents=out}
/* ---------- theme ---------- */
const $=id=>document.getElementById(id);
let C={},tlDirty=true;const probe=document.createElement('i');probe.style.display='none';document.body.appendChild(probe);
const readTheme=()=>{for(const k of['bg','surface','surface2','line','ink','mute','faint','crit','warn','sel','node','ok']){probe.style.color=`var(--${k})`;C[k]=getComputedStyle(probe).color}tlDirty=true};
const al=(c,a)=>c.replace(/rgba?\(([^)]+)\)/,(m,v)=>{const p=v.split(',').slice(0,3);return `rgba(${p.join(',')},${a})`});
// the colour theme is this browser's choice (Settings › Display)
const THEMES=['auto','graphite','mocha','peri','cloud'];
const curTheme=()=>{let t='auto';try{t=localStorage.getItem('xray.theme')||'auto'}catch(e){}return THEMES.includes(t)?t:'auto'};
function setTheme(v,save){if(v==='auto')document.documentElement.removeAttribute('data-theme');else document.documentElement.setAttribute('data-theme',v);if(save)try{localStorage.setItem('xray.theme',v)}catch(e){}}
setTheme(curTheme());
readTheme();matchMedia('(prefers-color-scheme: dark)').addEventListener('change',readTheme);new MutationObserver(readTheme).observe(document.documentElement,{attributes:true,attributeFilter:['data-theme']});
const RM=matchMedia('(prefers-reduced-motion: reduce)').matches;
const wall0=Date.now();let skew=null,ARCH=null,archWait=false;const tOf=ms=>(ms+(ARCH?ARCH.shift:(skew||0))-wall0)/1000+300;const msOf=t=>Math.round((t-300)*1000+wall0-(ARCH?ARCH.shift:(skew||0)));const p2=(n,l=2)=>String(n).padStart(l,'0');
const fmt=t=>{const d=new Date(wall0+(t-300)*1000-(ARCH?ARCH.shift-(skew||0):0));return `${p2(d.getHours())}:${p2(d.getMinutes())}:${p2(d.getSeconds())}.${p2(d.getMilliseconds(),3)}`};
const fmtS=t=>fmt(t).slice(0,8);
const dur=d=>d<1?Math.round(d*1000)+'ms':d<60?d.toFixed(1)+'s':Math.floor(d/60)+L('web.dur')+Math.round(d%60)+L('web.dur_2');
const josa=w=>{const c=w.charCodeAt(w.length-1);return c>=0xAC00&&c<=0xD7A3&&(c-0xAC00)%28?L('web.c_2'):L('web.c_3')};
const esc=v=>String(v).replace(/[&<>"']/g,m=>({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'}[m]));
const nodeOf=id=>N[NI[id]];

/* ---------- layout ---------- */
const cv=$('scan'),ctx=cv.getContext('2d'),tl=$('tl'),tx=tl.getContext('2d');
let W=0,H=0,TW=0,TH=0,dpr=1,laneY=0,lblY=0,colW=0,gx0=0,rpY=0,rpStep=0,RROWS=1;const nhR=46;
const desk=()=>innerWidth>=960;
function layout(){dpr=Math.min(2,devicePixelRatio||1);W=cv.clientWidth;H=cv.clientHeight;cv.width=W*dpr;cv.height=H*dpr;TW=tl.clientWidth;TH=tl.clientHeight;tl.width=TW*dpr;tl.height=TH*dpr;tlDirty=true;
 // The map has its own section (status above, panel beside, timeline below): plain margins.
 const top=28,right=24,bottom=24;
 gx0=28;const gx1=W-right;const NC=Math.max(1,R.filter(x=>x.id!=='b').length),RPN=RP.length,RUP=RP.filter(n=>n.up),RDN=RP.filter(n=>!n.up&&!n.me);RROWS=Math.max(1,RUP.length,RDN.length);rpStep=RPN?Math.max(38,Math.min(nhR+12,(H*.38-60)/RROWS)):0;const RL=RPN?58+RROWS*rpStep:0;colW=(gx1-gx0)/NC;const nw=Math.min(140,colW-36);let nh=44,gap=12;
 const cnt={};N.forEach(n=>{if(!n.hide)cnt[n.r]=(cnt[n.r]||0)+1});const MR=Math.max(5,...R.filter(x=>x.id!=='b').map(x=>cnt[x.id]||0)),NB=Math.max(2,cnt.b||0);
 laneY=H-bottom-nh-RL;lblY=top;const y0=top+26,avail=laneY-40-y0;if(MR*(nh+gap)>avail){gap=MR>5?6:8;nh=Math.max(MR>5?24:32,Math.floor(avail/MR)-gap)}laneY=Math.min(laneY,y0+MR*(nh+gap)+64);
 N.forEach(n=>{n.w=nw;n.h=nh;if(n.hide){n.x=n.y=n.cx=n.cy=-1e4;return}if(n.r==='b'){const c1=gx0+colW*.5,c5=gx0+colW*(NC-.5);n.x=c1+(c5-c1)*n.row/(NB-1)-nw/2;n.y=laneY}else{const ci=RI[n.r];n.x=gx0+ci*colW+(colW-nw)/2;n.y=y0+(MR-cnt[n.r])*(nh+gap)/2+n.row*(nh+gap)}n.cx=n.x+nw/2;n.cy=n.y+nh/2});
 rpY=laneY+nh+58;{const cols=(RUP.length?[RUP]:[]).concat([RP.filter(n=>n.me)],RDN.length?[RDN]:[]),rw=Math.min(250,Math.max(160,(gx1-gx0)/3.6-30)),pw=(()=>{ctx.font='600 12px Geist,"Noto Sans KR",system-ui';return Math.max(80,...RP.filter(n=>!n.me).map(n=>ctx.measureText(rpLag(n)).width+14))})(),cs=Math.min(rw+pw+70,(gx1-gx0-rw-40)/Math.max(1,cols.length-1)),hh=rpStep-10;
  cols.forEach((col,ci)=>col.forEach((n,i)=>{n.w=rw;n.h=hh;n.x=gx0+16+ci*cs;n.y=rpY+(RROWS-col.length)*rpStep/2+i*rpStep}))}
 E.forEach(e=>{const A=nodeOf(e.a),B=nodeOf(e.b);let p0,p3,c1,c2,back=false;if(A.hide||B.hide){e.g=null;return}
  if(A.r==='b'){p0=[A.cx,A.y];p3=[B.cx,B.y+B.h];const k=(p0[1]-p3[1])*.5;c1=[p0[0],p0[1]-k];c2=[p3[0],p3[1]+k]}
  else if(A.r===B.r){p0=[A.x,A.cy];p3=[B.x,B.cy];const k=18+Math.abs(B.row-A.row)*6;c1=[A.x-k,A.cy];c2=[B.x-k,B.cy]}
  else if(RI[B.r]>RI[A.r]){p0=[A.x+A.w,A.cy];p3=[B.x,B.cy];const dx=(p3[0]-p0[0])/2;c1=[p0[0]+dx,p0[1]];c2=[p3[0]-dx,p3[1]]}
  else{back=true;p0=[A.cx,A.y];p3=[B.cx,B.y];c1=[p0[0],lblY-4];c2=[p3[0],lblY-4]}
  e.g={p0,c1,c2,p3,back}});
 GB={x0:gx0+10,y0:top+16,x1:gx1-16,y1:H-bottom+nh-RL};if(GM){N.forEach(n=>{n.ax=n.pin?n.pin[0]:n.cx;n.ay=n.pin?n.pin[1]:n.cy;if(n.gx==null){n.gx=n.cx;n.gy=n.cy;n.vx=0;n.vy=0}});heat=1;graphGeom()}}
/* ---------- graph view: force-directed, clustered by area (like a note graph) ---------- */
let relayout=false,GM=false,GB=null,heat=1,hoverNode=null,dragN=null,dragMoved=false;
try{GM=localStorage.getItem('xray.view')==='graph'}catch(e){}
// Graph forces, set in settings > graph (kept in this browser). 1 = the built-in strength.
const GP0={space:1,link:110,area:1,flow:1};let GP=Object.assign({},GP0);
try{Object.assign(GP,JSON.parse(localStorage.getItem('xray.graph')||'{}'))}catch(e){}
function setGP(k,v){GP[k]=v;try{localStorage.setItem('xray.graph',JSON.stringify(GP))}catch(e){}heat=1}
const nodeR=n=>n.src==='rate'?11:Math.min(30,10+5*Math.sqrt(n.occ||0));
function graphGeom(){N.forEach(n=>{const r=nodeR(n);n.gr=r;n.cx=n.gx;n.cy=n.gy;n.x=n.gx-r;n.y=n.gy-r;n.w=n.h=2*r});
 E.forEach(e=>{const A=nodeOf(e.a),B=nodeOf(e.b);if(!A||!B||A.hide||B.hide)return;const dx=B.cx-A.cx,dy=B.cy-A.cy,d=Math.hypot(dx,dy)||1,ux=dx/d,uy=dy/d;
  const p0=[A.cx+ux*A.gr,A.cy+uy*A.gr],p3=[B.cx-ux*B.gr,B.cy-uy*B.gr];e.g={p0,p3,c1:[p0[0]+(p3[0]-p0[0])/3,p0[1]+(p3[1]-p0[1])/3],c2:[p0[0]+(p3[0]-p0[0])*2/3,p0[1]+(p3[1]-p0[1])*2/3],back:false}})}
function simStep(dt){if(!GB)return;const k=Math.min(1,dt*60)*Math.max(.15,heat);heat=Math.max(0,heat-dt*.25);
 const cen={};N.forEach(n=>{const c=cen[n.r]||(cen[n.r]={x:0,y:0,k:0});c.x+=n.gx;c.y+=n.gy;c.k++});
 for(let i=0;i<N.length;i++){const a=N[i];let fx=0,fy=0;
  for(let j=0;j<N.length;j++){if(i===j)continue;const b=N[j];let dx=a.gx-b.gx,dy=a.gy-b.gy,d2=dx*dx+dy*dy;if(d2<1){dx=Math.random()-.5;dy=Math.random()-.5;d2=1}const d=Math.sqrt(d2),min=a.gr+b.gr+46*GP.space;
   let f=2600*GP.space*GP.space/d2;if(d<min)f+=(min-d)*.25;fx+=dx/d*f;fy+=dy/d*f}
  const c=cen[a.r];fx+=(c.x/c.k-a.gx)*.02*GP.area;fy+=(c.y/c.k-a.gy)*.02*GP.area;   // stay with the area
  fx+=(a.ax-a.gx)*.006*GP.flow;fy+=(a.ay-a.gy)*.006*GP.flow;                         // keep the left-to-right flow
  a.fx_=fx;a.fy_=fy}
 E.forEach(e=>{const A=nodeOf(e.a),B=nodeOf(e.b);if(!A||!B||A===B||A.hide||B.hide)return;const dx=B.gx-A.gx,dy=B.gy-A.gy,d=Math.hypot(dx,dy)||1,f=(d-GP.link)*.012*(A.r===B.r?1:.35);A.fx_+=dx/d*f;A.fy_+=dy/d*f;B.fx_-=dx/d*f;B.fy_-=dy/d*f});
 N.forEach(n=>{if(n===dragN||n.pin){n.vx=n.vy=0;if(n.pin&&n!==dragN){n.gx=n.pin[0];n.gy=n.pin[1]}return}n.vx=(n.vx+n.fx_*k)*.82;n.vy=(n.vy+n.fy_*k)*.82;const sp=Math.hypot(n.vx,n.vy);if(sp>14){n.vx*=14/sp;n.vy*=14/sp}
  n.gx=Math.max(GB.x0+n.gr,Math.min(GB.x1-n.gr,n.gx+n.vx));n.gy=Math.max(GB.y0+n.gr,Math.min(GB.y1-n.gr-16,n.gy+n.vy))});
 graphGeom()}
const nbr=id=>{const o=new Set([id]);E.forEach(e=>{if(e.a===id)o.add(e.b);if(e.b===id)o.add(e.a)});return o};
function setView(g){GM=g;try{localStorage.setItem('xray.view',g?'graph':'map')}catch(e){}document.querySelectorAll('#viewSeg button').forEach(b=>b.classList.toggle('on',(b.dataset.view==='graph')===g));relayout=true}
function drawGraph(c,occ,who,dt,clock){const hl=hoverNode||selNode,near=hl?nbr(hl):null;
 const cen={};N.forEach(n=>{if(n.hide)return;const q=cen[n.r]||(cen[n.r]={x:0,y:0,k:0,top:1e9,hot:0});q.x+=n.cx;q.y+=n.cy;q.k++;q.top=Math.min(q.top,n.cy-n.gr);q.hot=Math.max(q.hot,n.glow)});
 R.forEach(r=>{const q=cen[r.id];if(!q)return;c.font='500 12px Geist,"Noto Sans KR",system-ui';c.textAlign='center';c.textBaseline='bottom';c.fillStyle=al(q.hot>.3?C.crit:C.mute,.85);c.fillText(r.n,q.x/q.k,q.top-22)});
 N.forEach((n,i)=>{if(n.hide)return;const v=occ[i],lv=n.lvl;n.occ=n.src==='rate'||(n.u&&n.u.kind==='metric')?0:v;n.glow+=((lv>=2?1:lv===1?.35:0)-n.glow)*Math.min(1,dt*3);const dim=near&&!near.has(n.id),A=dim?.25:1,r=n.gr;
  if(n.glow>.02){const g=c.createRadialGradient(n.cx,n.cy,r*.5,n.cx,n.cy,r*3);g.addColorStop(0,al(lv>=2?C.crit:C.warn,.3*n.glow*A));g.addColorStop(1,al(C.crit,0));c.fillStyle=g;c.fillRect(n.cx-r*3,n.cy-r*3,r*6,r*6)}
  c.beginPath();c.arc(n.cx,n.cy,r,0,7);const col=lv>=2?C.crit:lv===1?C.warn:v>0?C.ink:C.faint;c.fillStyle=v>0||lv?al(col,(lv?.9:.75)*A):al(C.node,A);c.fill();
  c.lineWidth=n.id===selNode?2.5:1;c.strokeStyle=n.id===selNode?C.sel:al(lv?col:C.line,A);c.stroke();
  if(showCov){c.beginPath();c.arc(n.cx,n.cy,r+3,0,7);c.strokeStyle=COV[n.cov][1];c.lineWidth=2;c.stroke()}
  const txt=nTxt(n,v);
  if(n.src!=='rate'&&!(n.u&&n.u.kind==='metric')&&v>0){c.font='600 12px Geist,"Noto Sans KR",system-ui';c.textAlign='center';c.textBaseline='middle';c.fillStyle=al(C.bg,A);c.fillText(txt,n.cx,n.cy+.5)}
  c.font=`${n.id===hl?600:500} 12px Geist,"Noto Sans KR",system-ui`;c.textAlign='center';c.textBaseline='top';c.fillStyle=al(v>0||lv?C.ink:C.mute,A);c.fillText(n.s+(n.src==='rate'?' '+txt:''),n.cx,n.cy+r+5);
  const list=who[i];if(list.length&&n.src!=='rate'){list.slice(0,24).forEach(([s,g],k)=>{const an=k/Math.min(24,list.length)*Math.PI*2-Math.PI/2,x=n.cx+Math.cos(an)*(r+5),y=n.cy+Math.sin(an)*(r+5),me=s.pid===sel;
   c.beginPath();c.arc(x,y,me?3.2:1.8,0,7);c.fillStyle=me?C.sel:g.itx?C.crit:al(C.ink,.55*A);c.fill();if(g.itx&&!RM){c.beginPath();c.arc(x,y,4.5+Math.sin(clock*4)*1.1,0,7);c.strokeStyle=al(C.crit,.6);c.stroke()}})}})}
const ro=new ResizeObserver(layout);ro.observe(cv);ro.observe($('tlBox'));
const bez=(g,t)=>{const m=1-t,a=m*m*m,b=3*m*m*t,c=3*m*t*t,d=t*t*t;return[a*g.p0[0]+b*g.c1[0]+c*g.c2[0]+d*g.p3[0],a*g.p0[1]+b*g.c1[1]+c*g.c2[1]+d*g.p3[1]]};
const onEdge=(ei,from,f)=>bez(E[ei].g,E[ei].a===from?f:1-f);

/* ---------- flow particles ---------- */
let sparks=[];
function spawn(s,a,b){const r=route(a,b);if(!r.length)return;const isSel=s.pid===sel;if(!isSel&&sparks.length>360)return;r.forEach(([,ei])=>E[ei].h+=isSel?2.5:1);sparks.push({r,age:0,dur:Math.min(.9,r.length*.22),sel:isSel,hot:nodeOf(b).lvl>=2})}
function sync(){S.forEach(s=>s.cur=segIdx(s,T));sparks=[]}
function advance(T1){let bud=70;for(const s of S){while(s.cur<s.segs.length-1&&s.segs[s.cur].b<=T1){const a=s.segs[s.cur].n;s.cur++;const b=s.segs[s.cur].n;if(a!==b&&(bud-->0||s.pid===sel))spawn(s,a,b)}}}
sync();

/* ---------- drawing ---------- */
const rr=(c,x,y,w,h,r)=>{c.beginPath();c.roundRect?c.roundRect(x,y,w,h,r):c.rect(x,y,w,h)};
function occNow(){const occ=new Float32Array(N.length),who=N.map(()=>[]);for(const s of S){const g=s.segs[s.cur];if(!g||g.gone)continue;if(g.act){occ[NI[g.n]]++;who[NI[g.n]].push([s,g])}else if(s.pid===sel)who[NI[g.n]].push([s,g])}for(const k in rate)occ[NI[k]]=rate[k](T);uvals(occ,T,s=>s.segs[s.cur],who);return[occ,who]}
function draw(dt,clock){const c=ctx;c.setTransform(dpr,0,0,dpr,0,0);c.clearRect(0,0,W,H);
 const [occ,who]=occNow();
 if(!GM){c.fillStyle=al(C.faint,.35);for(let x=gx0;x<W;x+=24)for(let y=lblY-10;y<H;y+=24)c.fillRect(x,y,1,1)}
 if(!GM)R.forEach((r,ri)=>{const ns=N.filter(n=>n.r===r.id&&!n.hide);if(!ns.length)return;const x=Math.min(...ns.map(n=>n.x))-10,y=Math.min(...ns.map(n=>n.y))-10,x2=Math.max(...ns.map(n=>n.x+n.w))+10,y2=Math.max(...ns.map(n=>n.y+n.h))+(r.id==='b'?10:22);
  const hot=Math.max(...ns.map(n=>n.glow));
  if(hot>.02){const cx=(x+x2)/2,cy=(y+y2)/2,rad=Math.max(x2-x,y2-y)*.9;const g=c.createRadialGradient(cx,cy,10,cx,cy,rad);g.addColorStop(0,al(C.crit,.22*hot));g.addColorStop(1,al(C.crit,0));c.fillStyle=g;c.fillRect(cx-rad,cy-rad,rad*2,rad*2)}
  rr(c,x,y,x2-x,y2-y,14);c.fillStyle=al(C.surface2,.55);c.fill();
  c.font='500 12px Geist,"Noto Sans KR",system-ui';c.textBaseline='bottom';c.textAlign='left';c.fillStyle=hot>.3?C.crit:C.mute;c.fillText(r.n,x+2,r.id==='b'?y-6:lblY+18)});
 E.forEach((e,i)=>{e.h*=Math.exp(-dt*1.4);const g=e.g;if(!g)return;c.beginPath();c.moveTo(g.p0[0],g.p0[1]);c.bezierCurveTo(g.c1[0],g.c1[1],g.c2[0],g.c2[1],g.p3[0],g.p3[1]);
  const a=Math.min(1,e.h*.06),hl=GM&&(hoverNode||selNode),on=!hl||e.a===hl||e.b===hl;c.strokeStyle=al(C.ink,((g.back?.06:.1)+.45*a)*(on?1:.25)+(hl&&on?.25:0));c.lineWidth=1+Math.min(2.5,e.h*.12);c.setLineDash(g.back?[3,4]:[]);c.stroke()});c.setLineDash([]);
 for(const k in rate){const v=rate[k](T),f=k==='m.evict'?v/2500:v/3;route('m.buf',k).concat(k==='m.evict'?route('m.evict','s.write'):route('d.wsync','d.arch')).forEach(([,ei])=>E[ei].h+=f*dt*2)}
 if(sel!=null){const s=S.find(x=>x.pid===sel);let i0=s.cur;while(i0>0&&s.segs[i0].a>T-8)i0--;
  for(let i=i0;i<s.cur;i++){const a=s.segs[i].n,b=s.segs[i+1].n;if(a===b)continue;const ag=Math.max(0,1-(T-s.segs[i+1].a)/8);
   for(const [f,ei] of route(a,b)){c.beginPath();for(let k=0;k<=20;k++){const p=onEdge(ei,f,k/20);k?c.lineTo(p[0],p[1]):c.moveTo(p[0],p[1])}c.strokeStyle=al(C.sel,.2+.7*ag);c.lineWidth=1.5+2*ag;c.stroke()}}}
 sparks=sparks.filter(sp=>{sp.age+=dt;const f=sp.age/sp.dur;if(f>=1)return false;
  const pos=q=>{q=Math.max(0,Math.min(sp.r.length-1e-4,q));const k=Math.floor(q),[from,ei]=sp.r[k];return onEdge(ei,from,q-k)};
  const col=sp.sel?C.sel:sp.hot?C.crit:C.ink,q=f*sp.r.length;
  if(RM){const p=pos(sp.r.length);c.fillStyle=al(col,.7);c.beginPath();c.arc(p[0],p[1],2.5,0,7);c.fill();return true}
  c.beginPath();for(let k=0;k<=8;k++){const p=pos(q-k*.035);k?c.lineTo(p[0],p[1]):c.moveTo(p[0],p[1])}c.strokeStyle=al(col,sp.sel?.95:sp.hot?.8:.45);c.lineWidth=sp.sel?2.6:1.6;c.lineCap='round';c.stroke();return true});
 const spark=(n,x,y,w,h)=>{const i=NI[n.id],k=Math.min(hist.length,120);let mx=1;for(let j=hist.length-k;j<hist.length;j++)if(hist[j].t<=T)mx=Math.max(mx,hist[j].c[i]);c.beginPath();let first=true;for(let j=hist.length-k;j<hist.length;j++){const hh=hist[j];if(hh.t>T)break;const px=x+(j-(hist.length-k))/(k-1)*w,py=y+h-hh.c[i]/mx*h;first?c.moveTo(px,py):c.lineTo(px,py);first=false}c.stroke()};
 drawRepl(c,clock);
 if(GM){drawGraph(c,occ,who,dt,clock);return}
 N.forEach((n,i)=>{if(n.hide)return;const v=occ[i],lv=n.lvl;n.glow+=((lv>=2?1:lv===1?.35:0)-n.glow)*Math.min(1,dt*3);
  if(n.glow>.02){const g=c.createRadialGradient(n.cx,n.cy,4,n.cx,n.cy,n.w*.75);g.addColorStop(0,al(lv>=2?C.crit:C.warn,.28*n.glow));g.addColorStop(1,al(C.crit,0));c.fillStyle=g;c.fillRect(n.cx-n.w,n.cy-n.w,n.w*2,n.w*2)}
  rr(c,n.x,n.y,n.w,n.h,10);c.fillStyle=C.node;c.fill();c.lineWidth=n.id===selNode?2:1;c.strokeStyle=n.id===selNode?C.sel:lv>=2?C.crit:lv===1?C.warn:C.line;c.stroke();
  if(showCov){c.fillStyle=COV[n.cov][1];rr(c,n.x,n.y,4,n.h,[10,0,0,10]);c.fill()}
  const isRate=n.src==='rate'||!!(n.u&&n.u.kind==='metric'),txt=nTxt(n,v),dc=lv>=2?C.crit:lv===1?C.warn:v>0?C.ink:C.faint;
  c.fillStyle=dc;c.beginPath();c.arc(n.x+12,n.y+15,3,0,7);c.fill();
  c.font='600 13px Geist,"Noto Sans KR",system-ui';c.textAlign='right';c.textBaseline='middle';c.fillStyle=lv>=1?dc:v>0?C.ink:C.faint;const tw=c.measureText(txt).width;c.fillText(txt,n.x+n.w-10,n.y+15);
  c.font='500 13px Geist,"Noto Sans KR",system-ui';c.textAlign='left';c.fillStyle=v>0||lv?C.ink:C.mute;const room=n.w-30-tw-8;let lb=c.measureText(n.n).width<=room?n.n:n.s;if(c.measureText(lb).width>room){while(lb.length>1&&c.measureText(lb+'…').width>room)lb=lb.slice(0,-1);lb+='…'}c.fillText(lb,n.x+21,n.y+15);
  if(n.h>=40){c.strokeStyle=al(lv>=2?C.crit:C.mute,.55);c.lineWidth=1;spark(n,n.x+10,n.y+n.h-15,n.w-20,9)}
  const list=who[i];if(list.length&&!isRate){const max=Math.floor((n.w-6)/7);list.slice(0,max).forEach(([s,g],k)=>{const x=n.x+6+k*7,y=n.y+n.h+6,me=s.pid===sel;c.beginPath();c.arc(x,y,me?3.4:2.2,0,7);c.fillStyle=me?C.sel:g.itx?C.crit:al(lv>=2?C.crit:C.ink,lv>=2?.85:.5);c.fill();if(g.itx&&!RM){c.beginPath();c.arc(x,y,5+Math.sin(clock*4)*1.2,0,7);c.strokeStyle=al(C.crit,.6);c.stroke()}})}});
}
function drawTl(){const c=tx;c.setTransform(dpr,0,0,dpr,0,0);c.clearRect(0,0,TW,TH);const t0=now-HS,X=t=>(t-t0)/HS*TW;let mx=6;hist.forEach(h=>mx=Math.max(mx,tot(h.c)));const yb=TH-8;
 incidents.forEach(inc=>{c.fillStyle=al(C.crit,.1);c.fillRect(X(inc.a),0,Math.max(2,X(inc.b)-X(inc.a)),yb)});
 // the floor is always drawn, so a quiet server shows a flat line on the bottom instead of nothing
 c.fillStyle=al(C.mute,.35);c.fillRect(0,yb,TW,1);
 if(hist.length){const pts=hist.map(h=>[X(h.t),yb-tot(h.c)/mx*(yb-14)]);
  c.beginPath();pts.forEach(([x,y],i)=>i?c.lineTo(x,y):c.moveTo(x,y));c.lineTo(pts[pts.length-1][0],yb);c.lineTo(pts[0][0],yb);c.closePath();c.fillStyle=al(C.mute,.28);c.fill();
  c.beginPath();pts.forEach(([x,y],i)=>i?c.lineTo(x,y):c.moveTo(x,y));c.strokeStyle=al(C.mute,.9);c.lineWidth=1.5;c.stroke()}
 incidents.forEach(inc=>{c.beginPath();let f=true;hist.forEach(h=>{if(h.t<inc.a||h.t>inc.b)return;const y=yb-gsum(h.c,inc.g)/mx*(yb-14);f?(c.moveTo(X(h.t),yb),c.lineTo(X(h.t),y)):c.lineTo(X(h.t),y);f=false});c.lineTo(X(inc.b),yb);c.closePath();c.fillStyle=al(C.crit,.7);c.fill();
  const x=X(inc.a);c.fillStyle=C.crit;c.beginPath();c.moveTo(x,1);c.lineTo(x+5,6);c.lineTo(x,11);c.lineTo(x-5,6);c.fill();c.font='500 11.5px Geist,"Noto Sans KR",system-ui';c.textBaseline='middle';c.textAlign='left';c.fillStyle=C.ink;if(X(inc.b)-x>34||TW>500)c.fillText(inc.g.n,x+8,7)});
 if(sel!=null){const s=S.find(q=>q.pid===sel);for(const g of s.segs){if(g.b<t0||g.a>now||!g.act)continue;c.fillStyle=g.itx||g.n.startsWith('c.')?C.crit:C.sel;c.fillRect(X(Math.max(g.a,t0)),TH-4,Math.max(1,X(Math.min(g.b,now))-X(Math.max(g.a,t0))),3)}}
 const lp=dragL||LOOP;if(lp){c.fillStyle=al(C.sel,.16);c.fillRect(X(lp.a),0,X(lp.b)-X(lp.a),TH);c.fillStyle=C.sel;c.fillRect(X(lp.a)-1,0,2,TH);c.fillRect(X(lp.b)-1,0,2,TH)}
 const px=X(T);if(mode!=='live'&&!lp){c.fillStyle=al(C.bg,.55);c.fillRect(px,0,TW-px,TH)}c.fillStyle=C.ink;c.fillRect(px-1,0,2,TH)}

/* ---------- analysis for the finding ---------- */
const avgC=(T1,n)=>{const o=new Float32Array(N.length);let k=0;for(let i=hist.length-1;i>=0&&k<n;i--)if(hist[i].t<=T1){hist[i].c.forEach((v,j)=>o[j]+=v);k++}return o.map(v=>v/Math.max(1,k))};
const med=i=>{const a=hist.map(h=>h.c[i]).sort((p,q)=>p-q);return a[a.length>>1]};
let F={};
function analyse(){const a=avgC(T,12),ta=tot(a),c=CR(),ws=c.wait_sessions,wr=c.wait_ratio,ev=c.evict_ratio,ar=c.archive_ready;
 N.forEach((n,i)=>{const m=med(i),v=a[i];
  // evictions: times the usual (floor 500/s), warning at most; archive: files waiting; sessions: count AND times the usual
  if(n.id==='m.evict'){const r=v/Math.max(500,m);n.lvl=v>=500&&r>=ev.warn?1:0}
  else if(n.src==='rate')n.lvl=v>=ar.crit?2:v>=ar.warn?1:0;
  else{const r=v/Math.max(.25,m);n.lvl=v>=ws.crit&&r>=wr.crit?2:v>=ws.warn&&r>=wr.warn?1:0}});
 UNI.forEach(i=>{N[i].lvl=ulvl(N[i],a[i],i)});
 let best=null,bv=0;GRP.forEach(g=>{const v=gsum(a,g);if(v>bv){bv=v;best=g}});const share=ta?bv/ta:0;
 F={ta,a,g:null};if(best&&bv>=3&&share>=.35){const bi=best.ns.map(id=>NI[id]);const base=bi.reduce((s,i)=>s+med(i),0)+.5;F={ta,a,g:best,v:bv,share,ratio:bv/base}}}
function finding(){if(LIVE&&mode==='live'&&(V||stale())){findingLive(V,false);return}if(LIVE&&mode!=='live'){findingAt();return}
 let k,h,why='',acts='';const a=F.a||new Float32Array(N.length);
 if(!F.g){k=F.ta<3?'idle':'ok';h=F.ta<3?L('web.el'):L('web.el_2');why=L('web.el_7')}
 else{const g=F.g;k=sevOf('sim',{base:'ok',load:VCPU?F.ta/VCPU*100:0,ratio:F.ratio});h=g.id==='cpu'?L('web.g'):`${g.n}${josa(g.n)} ${L('web.g_2')}`;
  if(g.id==='lock'){[why,acts]=blocker()}
  else if(g.id==='io'){const c=S.find(s=>s.kind==='ckpt'),x=c&&c.segs[c.cur];why=`${L('web.k_2',{v:x&&x.act&&!x.gone?` ${L('web.k',{pid:c.pid})}`:''})} ${fmtRate('m.evict',rate['m.evict'](T))}`}
  else if(g.id==='cpu'){const n=S.filter(s=>{const x=s.segs[s.cur];return x&&(x.n==='q.exec'||x.n==='q.cpuq')}).length;why=`${L('web.x',{n,VCPU})}`}
  else why=g.ns.map(id=>nodeOf(id).n).join(', ')+L('web.x_2')}
 const segs=GRP.map(g=>({l:g.n,v:gsum(a,g),hot:F.g&&F.g.id===g.id})).concat([{l:L('web.mx_run'),v:a[NI['q.exec']]||0,hot:false}]);
 if(!F.g)sevOf('sim',{base:k});
 statusView({k,h,why,acts,aas:F.ta||0,cores:VCPU,segs,ic:F.g?F.g.id:k,name:F.g?domName(k,F.g.n):null,share:F.g?F.share:null,sk:'sim'})}
/* Card colour: whether it is a problem, apart from where the time goes. Blue quiet, green normal (even when
   one wait class takes most of the time), amber when over the vCPUs, at least twice the usual or warned,
   red when that lasts 30 s while over the vCPUs or 2.5x the usual, on a critical warning, or when cut off.
   key null (replay): no timer, so at most amber. */
const HOT={},WAS={},RSN={};
function sevOf(key,{base,lvl=0,why='',warn=0,crit=0,down=false,hold=30000}){if(down)return'stale';
 // lvl: the server's judgment against the criteria (0/1/2, Criteria). Red only once critical has held for `hold` ms.
 const r=lvl>0?'crit':warn>0?'warn':null,amber=!!r,t=Date.now();
 if(key!=null){WAS[key]=amber;RSN[key]=r==='crit'?(why||L('web.rs_usual')):r==='warn'?L('web.rs_warn'):null;if(lvl>=2)HOT[key]=HOT[key]||t;else delete HOT[key]}
 if(crit>0)return'bad';if(lvl>=2&&key!=null&&t-HOT[key]>=hold)return'bad';
 return amber?'busy':base==='idle'?'idle':'ok'}
const sevWhy=key=>RSN[key]||null;
const rsNote=v=>(v&&v.reasons&&v.reasons[0]&&v.reasons[0].note)||'';
/* What the card shows changes only once the new state has held: 3 s to get worse, 15 s to get better or
   to name another wait class. The numbers (gauge, bars, tiles) stay live. key null (replay): no holding. */
const STB={},SEVR={idle:0,ok:1,none:1,busy:2,bad:3,stale:3};
function steady(key,id,sev,p){if(key==null)return p;const t=Date.now(),s=STB[key];if(!s)return(STB[key]={id,sev,p,c:null,cs:0}).p;
 if(id===s.id){s.p=p;s.c=null;return p}
 if(s.c!==id){s.c=id;s.cs=t}
 if(t-s.cs>=(sev>s.sev?3000:15000))Object.assign(s,{id,sev,p,c:null});return s.p}
const domName=(k,n)=>k==='ok'||k==='idle'?L('web.cls_mostly',{v:n}):n;
/* the largest "value / usual" among the evidence (0 while the baseline is being learned) */
const evRatio=v=>(v&&v.evidence||[]).reduce((m,e)=>e.ratio!=null?Math.max(m,e.ratio):m,0);
const hwCount=lvl=>HEALTH?HEALTH.warnings.filter(w=>(w.level==='critical')===(lvl==='critical')).length:0;
/* the status area: a coloured state badge, the DB load gauge, the wait mix bar and tiles of loaded nodes */
const SK={idle:'var(--idle)',ok:'var(--ok)',busy:'var(--warn)',bad:'var(--crit)',stale:'var(--crit)',none:'var(--faint)'};
const SKL={idle:L('web.st_idle'),ok:L('web.st_ok'),busy:L('web.st_busy'),bad:L('web.st_bad'),stale:L('web.st_stale'),none:L('web.st_none')};
const CLS={lock:L('web.GRP'),io:L('web.GRP_2'),cpu:L('web.GRP_3'),wal:L('web.GRP_4'),sync_rep:L('web.cls_sync'),lwlock:L('web.cls_lwlock'),buffer_pin:L('web.cls_pin')};
const SHORT={idle:L('web.cls_idle'),ok:L('web.cls_ok')};
/* white line icons for the status card, 24x24 */
const ICO={cpu:'<rect x="6" y="6" width="12" height="12" rx="2"/><rect x="9.5" y="9.5" width="5" height="5"/><path d="M9 2v4M15 2v4M9 18v4M15 18v4M2 9h4M2 15h4M18 9h4M18 15h4"/>',
 io:'<ellipse cx="12" cy="5.5" rx="7.5" ry="2.5"/><path d="M4.5 5.5v13c0 1.4 3.4 2.5 7.5 2.5s7.5-1.1 7.5-2.5v-13M4.5 12c0 1.4 3.4 2.5 7.5 2.5s7.5-1.1 7.5-2.5"/>',
 wal:'<path d="M6 3h9l4 4v14H6z"/><path d="M15 3v4h4M9 11h7M9 15h7M9 19h4"/>',
 lock:'<rect x="5" y="11" width="14" height="10" rx="2"/><path d="M8 11V7a4 4 0 0 1 8 0v4M12 15v2"/>',
 sync_rep:'<path d="M4 9h13l-3-3M20 15H7l3 3"/>',buffer_pin:'<path d="M9 3h6l-1 6 4 4H6l4-4zM12 13v8"/>',mem:'<rect x="3" y="7" width="18" height="10" rx="1.5"/><path d="M7 7v10M11 7v10M15 7v10M3 20h18"/>',
 ok:'<circle cx="12" cy="12" r="9"/><path d="M8 12.5l3 3 5-6"/>',idle:'<path d="M20 14.5A8 8 0 1 1 9.5 4a6.5 6.5 0 0 0 10.5 10.5z"/>',
 stale:'<path d="M12 3l10 18H2z"/><path d="M12 10v5M12 18v.5"/>',none:'<circle cx="12" cy="12" r="9"/><path d="M8 12h.01M12 12h.01M16 12h.01"/>'};
ICO.lwlock=ICO.lock;ICO.busy=ICO.bad=ICO.stale;
let LASTSV=null;
function statusView({k,h,why,acts,aas,cores,segs,ic,name,share,sk=null}){if(sk==='live')LASTSV={k,h,name};
 if(!name&&(k==='busy'||k==='bad')&&sk)name=sevWhy(sk);
 ({k,h,why,acts,ic,name,share}=steady(sk,`${k}|${name||''}|${ic||''}`,SEVR[k]??1,{k,h,why,acts,ic,name,share}));const col=SK[k]||SK.none,pct=cores>0?aas/cores*100:0;
 const big=name||SHORT[k]||h,tag=SKL[k]||SKL.none,svg=`<svg viewBox="0 0 24 24" aria-hidden="true">${ICO[ic]||ICO[k]||ICO.none}</svg>`;
 const gc=pct>=100?'var(--crit)':pct>=70?'var(--warn)':'var(--ok)';
 const sg=segs.filter(x=>x.v>=.05).sort((p,q)=>(q.hot-p.hot)||(q.v-p.v)),sum=sg.reduce((t,x)=>t+x.v,0);
 const tone=(x,i)=>x.hot?col:`color-mix(in srgb,var(--mute) ${Math.max(18,70-i*14)}%,transparent)`;
 const bar=sg.length?sg.map((x,i)=>`<i style="flex:${x.v.toFixed(2)};background:${tone(x,i)}" title="${esc(x.l)} ${x.v.toFixed(1)}"></i>`).join(''):'';
 const lgd=sg.slice(0,4).map((x,i)=>`<span><i style="background:${tone(x,i)}"></i>${esc(x.l)} <b>${x.v.toFixed(1)}</b></span>`).join('')||`<span class="muted">${L('web.verdictHtml_2')}</span>`;
 const a=F.a||new Float32Array(N.length),hot=N.map((n,i)=>({n,v:a[i]})).filter(x=>x.n.lvl>0||(x.n.src!=='rate'&&x.v>=.5)).sort((p,q)=>(q.n.lvl-p.n.lvl)||(q.v-p.v)).slice(0,6);
 const tmax=Math.max(1,cores,...hot.filter(x=>x.n.src!=='rate').map(x=>x.v));
 const tiles=hot.length?hot.map(({n,v})=>`<button class="tile l${n.lvl}" data-node="${n.id}" title="${esc(n.n)}"><span>${esc(n.s)}</span><b>${n.src==='rate'||(n.u&&n.u.kind==='metric')?esc(nTxt(n,v)):v.toFixed(1)}</b>${n.src==='rate'?'':`<u><i style="width:${Math.min(100,v/tmax*100).toFixed(0)}%"></i></u>`}</button>`).join(''):`<p class="muted">${L('web.mx_none')}</p>`;
 patch($('find'),`<div class="st st-${k}" style="--sc:${col}"><div class="sic">${svg}</div><div class="stx"><div class="sb"><span>${tag}</span>${share!=null?`<b>${L('web.cls_share',{v:Math.round(share*100)})}</b>`:''}</div><h1 title="${esc(h)}">${esc(big)}</h1>${why?`<p class="why">${esc(why)}</p>`:''}</div></div>
 <div class="mx"><div class="mt"><div class="mh"><span>${L('web.mx_load')}</span><b>${Math.round(pct)}%</b><small>${aas.toFixed(1)}${L('web.m')} / ${L('web.cpus',{n:cores})}</small></div><div class="gauge"><i style="width:${Math.min(100,pct/2).toFixed(1)}%;background:${gc}"></i><u></u></div></div>
 <div class="mt"><div class="mh"><span>${L('web.mx_mix')}</span></div><div class="stack">${bar}</div><div class="lgd">${lgd}</div></div></div>
 <div class="tl2"><div class="mh"><span>${L('web.mx_tiles')}</span></div><div class="tiles">${tiles}</div></div>`)}
/* simulation: which wait events make up the current bottleneck */
function simEv(){if(!F.g)return'';const rows=[];S.forEach(s=>{const x=s.segs[s.cur];if(x&&x.act&&F.g.ns.includes(x.n))rows.push(x.ev)});const m={};rows.forEach(e=>m[e]=(m[e]||0)+1);
  return `<div class="ev"><table>${Object.entries(m).sort((p,q)=>q[1]-p[1]).slice(0,5).map(([e,k])=>`<tr><td>${esc(e)}</td><td>${k}${L('web.m')}</td></tr>`).join('')}</table><p>${L('web.m_2')}</p></div>`}
/* who blocks the most lock waiters right now: [explanation, action buttons] */
function blocker(){const w={};S.forEach(s=>{const x=s.segs[s.cur];if(x&&!x.gone&&x.blk)w[s.pid]=x.blk});
 // Follow each waiter's chain to the session that is not waiting itself: the one to act on.
 const root=p=>{const seen=new Set();while(w[p]!=null&&!seen.has(p)){seen.add(p);p=w[p]}return p};
 const m={};Object.keys(w).forEach(p=>{const r=root(+p);m[r]=(m[r]||0)+1});const b=Object.entries(m).sort((p,q)=>q[1]-p[1])[0];
 if(!b)return['',''];const bs=S.find(s=>s.pid==b[0]);if(!bs)return[`${L('web.bs',{v:b[0],v2:b[1]})}`,''];const bg=bs.segs[bs.cur];
 return[`${L('web.bg_2',{v:b[0],app:bs.app,v2:bg&&bg.itx?`${L('web.bg',{v:Math.round(T-bg.a)})}`:L('web.c_3'),v3:b[1]})}`,`${L('web.bg_3',{v:b[0]})}</button>`]}
/* replaying the blocker: jump back to where its transaction began (within the history kept in memory, or stored history) */
/* live: the server's judgment (DB time per wait class, baseline evidence) */
let V=null,dataAge=-1,pgDown=false,wsUp=false,RG=null,EDITION='';
const TITLE={cpu:L('web.g'),io:L('web.TITLE'),wal:L('web.TITLE_2'),sync_rep:L('web.TITLE_3'),lock:L('web.TITLE_4'),lwlock:L('web.TITLE_5'),buffer_pin:L('web.TITLE_6')};
const stale=()=>LIVE&&(!wsUp||pgDown||dataAge<0||dataAge>3000);
function verdictHtml(v,withRule){return `<div class="ev"><table>${v.classes.filter(c=>c.aas>=.05).slice(0,7).map(c=>`<tr><td>${esc(c.label)}</td><td>${c.aas.toFixed(1)}${L('web.verdictHtml',{v:Math.round(c.share*100)})}</td></tr>`).join('')||`<tr><td class="muted">${L('web.verdictHtml_2')}</td><td></td></tr>`}</table>
 ${v.evidence.length?`<p><b>${L('web.verdictHtml_3')}</b></p>${v.evidence.slice(0,5).map(e=>`<p>· ${esc(e.note)}</p>`).join('')}`:''}
 ${withRule?`<p>${L('web.verdictHtml_4')}</p>`:''}</div>`}
/* replay: the server judges the shown moment from its memory or storage (VerdictAt) */
let VA=null,vaAsk=0,vaPend=0;
function findingAt(){const end=msOf(T),q=Math.round(end/250)*250,nowMs=Date.now();
 if((!VA||Math.abs(VA.end_ms-q)>=250)&&(!vaPend||nowMs-vaPend>2000)&&nowMs-vaAsk>300){vaAsk=vaPend=nowMs;wsSend({type:'verdict_at',end_ms:q,window_ms:10000})}
 if(VA&&Math.abs(VA.end_ms-end)<=3000){if(VA.verdict){findingLive(VA.verdict,true);return}
  statusView({k:'none',h:L('web.end'),why:L('web.end_2'),acts:'',aas:0,cores:VCPU,segs:[]});return}
 if(!VA)statusView({k:'none',h:L('web.end_3'),why:'',acts:'',aas:0,cores:VCPU,segs:[]})}
function findingLive(V,past){let k,h,why='',acts='';
 if(!past&&stale()){k='stale';h=!wsUp?L('web.el_8'):pgDown?L('web.el_9'):L('web.el_10');why=dataAge>0?`${L('web.el_11',{v:dur(dataAge/1000)})}`:L('web.el_12');
  const ce=(INSTS.find(x=>x.name===curInst())||{}).collect_error;if(wsUp&&!pgDown&&ce)why=`${L('web.ov_why_ext')} ${ce}`;
  statusView({k,h,why,acts,aas:0,cores:VCPU,segs:[],ic:'stale',sk:'live'});return}
 const sv=b=>sevOf(past?null:'live',{base:b,lvl:V.level||0,why:rsNote(V),hold:crHold(),warn:hwCount('warn'),crit:past?0:hwCount('critical')});
 if(V.state==='bottleneck'||V.state==='busy'){k=sv('ok');h=(V.state==='busy'?L('web.c_4'):'')+(TITLE[V.primary_class]||V.headline);
  if(V.primary_class==='lock')[why,acts]=blocker();if(past&&why)why+=L('web.c_7');if(!why)why=[rsNote(V),V.evidence.length?V.evidence[0].note:''].filter(Boolean).join(' · ')}
 else{k=V.state==='ok'||V.state==='idle'?sv(V.state):'none';h=V.state==='ok'?L('web.el_2'):V.state==='idle'?L('web.el'):L('web.c_8');why=V.evidence.length?V.evidence[0].note:L('web.el_7')}
 const hot=(V.state==='bottleneck'||V.state==='busy')&&V.classes.find(c=>c.class===V.primary_class);
 statusView({k,h,why,acts,sk:past?null:'live',aas:V.db_time_aas,cores:V.cpu_cores,ic:hot?V.primary_class:k,name:hot?domName(k,CLS[V.primary_class]||hot.label):null,share:hot?hot.share:null,segs:V.classes.map(c=>({l:c.label,v:c.aas,hot:(V.state==='bottleneck'||V.state==='busy')&&c.class===V.primary_class}))})}
/* why the shown moment was judged so: shown in the node pane when a node with an event in progress is selected */
function nodeWhy(n){if(!n.lvl)return'';let h='';
 if(LIVE){const v=mode==='live'?(stale()?null:V):(VA&&Math.abs(VA.end_ms-msOf(T))<=3000?VA.verdict:null);if(v&&(v.state==='bottleneck'||v.state==='busy'||v.evidence.length))h=verdictHtml(v,true)}
 else if(F.g&&F.g.ns.includes(n.id))h=simEv();
 return h?`<h3>${L('web.why_h')}</h3>${h}`:''}


/* ---------- host strip: CPU, memory, storage of the database host ---------- */
let HOST=null,HOSTS=[],hostSimAt=0;
const fmtB=b=>{if(!(b>0))return '0';const u=['B','KiB','MiB','GiB','TiB','PiB'];let i=0;while(b>=1024&&i<u.length-1){b/=1024;i++}return (b>=100||i===0?Math.round(b):b.toFixed(1))+' '+u[i]};
function hostIn(h){HOST=h;if(h.cpu_busy_pct!=null){HOSTS.push(h.cpu_busy_pct);if(HOSTS.length>60)HOSTS.shift()}hostBar()}
// demo: a host that follows the simulated load
function hostSim(){const t=Date.now();if(t-hostSimAt<2000)return;hostSimAt=t;const run=S.filter(s=>{const x=s.segs[s.cur];return x&&!x.gone&&(x.n==='q.exec'||x.n==='q.cpuq')}).length,io=S.filter(s=>{const x=s.segs[s.cur];return x&&!x.gone&&x.act&&String(x.n).startsWith('io')}).length;
 const G=1024**3,busy=Math.min(100,6+run/VCPU*100*.9+Math.random()*3),wal=1.4*G+Math.sin(t/9e4)*.3*G;
 hostIn({cpu_cores:VCPU,cpu_busy_pct:busy,cpu_iowait_pct:Math.min(30,io*1.5+Math.random()),run_queue:Math.max(0,run-VCPU),memory:{total_bytes:64*G,used_bytes:(21+busy/25)*G,avail_bytes:(43-busy/25)*G,cache_bytes:36*G},swap:{total_bytes:4*G,used_bytes:.1*G,avail_bytes:3.9*G},shared_buffers_bytes:16*G,
  disks:[{holds:['data'],path:'/var/lib/pgsql/18/data',total_bytes:500*G,used_bytes:212*G+(t%86400000)/864e5*G,avail_bytes:288*G},{holds:['wal'],path:'/pgwal',total_bytes:100*G,used_bytes:wal+3*G,avail_bytes:100*G-wal-3*G}],db_bytes:198*G,wal_bytes:wal,errors:[]})}
const hbar=(f,warn)=>{const p=Math.max(0,Math.min(1,f));return `<span class="hb"><i style="width:${(p*100).toFixed(1)}%${p>=(warn||.9)?';background:'+C.crit:p>=(warn||.9)-.15?';background:'+C.warn:''}"></i></span>`};
function hspark(){if(HOSTS.length<2)return '';const w=64,h=18,n=HOSTS.length;const pts=HOSTS.map((v,i)=>`${(i/(n-1)*w).toFixed(1)},${(h-1-v/100*(h-2)).toFixed(1)}`).join(' ');return `<svg class="hsp" viewBox="0 0 ${w} ${h}" width="${w}" height="${h}" aria-hidden="true"><polyline points="${pts}" fill="none" stroke="currentColor" stroke-width="1.2"/></svg>`}
// The host box at the top of the right panel: one row per resource, its detail on a second line.
function hostBar(){const el=$('host');if(!el)return;const h=HOST;
 if(!h){patch(el,`<div class="hrw"><span class="hk">${L('web.h_2')}</span><small class="hd muted">${LIVE?L('web.h'):''}</small></div>`);return}
 const row=(k,v,bar,d,t)=>`<div class="hrw"${t?` title="${t}"`:''}><span class="hk">${k}</span><b>${v}</b>${bar||'<span></span>'}${d?`<small class="hd">${d}</small>`:''}</div>`;
 const cpu=h.cpu_busy_pct!=null?row('CPU',`${Math.round(h.cpu_busy_pct)}%`,hbar(h.cpu_busy_pct/100,.85),`${L('web.cpu_2',{v:Math.round(h.cpu_iowait_pct||0),v2:(h.run_queue||0).toFixed(1),n:h.cpu_cores})}${hspark()}`,L('web.cpu')):row('CPU','',null,`<span class="muted">${L('web.cpu_3')}</span>`);
 const m=h.cgroup_memory||h.memory;
 const mem=m?row(L('region.m'),`${fmtB(m.used_bytes)} <small>/ ${fmtB(m.total_bytes)}</small>`,hbar(m.used_bytes/m.total_bytes),`${h.memory&&h.memory.cache_bytes?`${L('web.mem_3',{v:fmtB(h.memory.cache_bytes)})} `:''}shared_buffers ${fmtB(h.shared_buffers_bytes)}${h.swap&&h.swap.used_bytes>0?` ${L('web.mem_4')} ${fmtB(h.swap.used_bytes)}`:''}`,L('web.mem_5',{v:h.cgroup_memory?L('web.mem'):L('web.mem_2')})):'';
 const disks=(h.disks||[]).map(d=>{const tot=d.used_bytes+d.avail_bytes;return row(esc(d.holds.join('·')),`${fmtB(d.used_bytes)} <small>/ ${fmtB(tot)}</small>`,hbar(d.used_bytes/Math.max(1,tot),.85),esc(d.path||''),L('web.disks',{v:esc(d.path||''),v2:fmtB(d.avail_bytes)}))}).join('');
 const sz=h.db_bytes||h.wal_bytes?row(L('web.sz'),'',null,`DB ${fmtB(h.db_bytes)} · WAL ${fmtB(h.wal_bytes)}`):'';
 const er=!m&&h.errors&&h.errors.length?`<div class="hrw muted" title="${esc(h.errors.join('\n'))}"><small class="hd">${esc(h.errors[h.errors.length-1])}</small></div>`:'';
 patch(el,cpu+mem+disks+sz+er)}

/* ---------- inspector ---------- */
const nodeDot=n=>`<i class="ndot" style="background:${n.lvl>=2?C.crit:n.lvl===1?C.warn:C.faint}"></i>`;
const nodeTag=id=>{const n=nodeOf(id);return `<span class="tag"><i style="background:${n.lvl>=2?C.crit:n.lvl===1?C.warn:C.faint}"></i>${esc(n.s)}</span>`};
function paneSessions(){const rows=[];let idle=0;S.forEach(s=>{const g=s.segs[s.cur];if(!g||g.gone)return;if(!g.act){if(!s.bg)idle++;return}if(s.bg)return;rows.push([s,g,T-g.a])});rows.sort((a,b)=>(b[1].itx?1e9:b[2])-(a[1].itx?1e9:a[2]));
 const head=`<h2>${L('web.el_5')} <small>${rows.length}${L('web.head',{idle})}</small></h2><button class="btn svgo" data-svopen="1" title="${L('web.sv_open_title')}">${L('web.sv_open')}</button>`;
 const list=rows.length?rows.slice(0,40).map(([s,g,d])=>`<button class="it${s.pid===sel?' on':''}${g.itx?' blk':''}" data-pid="${s.pid}"><span class="p">${s.pid}</span><span class="m"><span>${g.itx?'idle in transaction':esc(g.ev)}</span><span>${esc(s.app)}${s.db?' · '+esc(s.db):''} · ${esc(nodeOf(g.n).s)}${(c=>c?' · '+c:'')(cpuTxt(s.pid,T,true))}</span></span><span class="t">${dur(d)}</span></button>`).join(''):`<p class="muted">${L('web.list')}</p>`;
 if(sel==null)return head+list;
 const s=S.find(x=>x.pid===sel),g=s.segs[s.cur],t0=now-HS,tt={};let sum=0;for(const q of s.segs){if(!q.act||q.b<t0||q.a>T)continue;const d=Math.min(q.b,T)-Math.max(q.a,t0);const k=q.itx?'cl.read':q.n;tt[k]=(tt[k]||0)+d;sum+=d}
 const bars=Object.entries(tt).sort((a,b)=>b[1]-a[1]).slice(0,6).map(([k,v])=>`<div class="rw"><span>${esc(nodeOf(k).s)}</span><span class="tr"><i style="width:${(v/sum*100).toFixed(1)}%;${k.startsWith('c.')||k==='cl.read'?'background:'+C.crit:''}"></i></span><b>${Math.round(v/sum*100)}%</b></div>`).join('');
 const lg=[];for(let k=Math.max(0,s.cur-16);k<=Math.min(s.segs.length-1,s.cur+8);k++){const q=s.segs[k];if(q.a>now)break;if(q.pre){lg.push(`<div class="lg pre"><span class="tm">${L('web.q')}</span><span class="muted">${L('web.q_2')}</span></div>`);continue}lg.push(`<button class="lg${k===s.cur?' now':''}" data-seek="${q.a}"><span class="tm">${fmt(q.a).slice(3)}</span><span>${esc(q.idle?L('web.el_3'):q.itx?'idle in transaction':q.ev)}</span><span class="d">${dur(Math.min(q.b,now)-q.a)}</span>${q.blk?`<span class="bk">${L('web.q_3',{blk:q.blk})}</span>`:''}</button>`)}
 return `<h2>PID ${s.pid} <small>${esc(s.app)}</small></h2>${whoTxt(s)?`<div class="muted"><small>${esc(whoTxt(s))}</small></div>`:''}<div>${nodeTag(g.n)} <span class="muted">${esc(g.itx?'idle in transaction':g.idle?L('web.el_3'):g.ev)} · ${dur(T-g.a)}</span></div>${(c=>c?`<div class="muted">${c} <small>${L('web.q_4')}</small></div>`:'')(cpuTxt(s.pid,T,!!g.act))}${g.q||s.q?`<div class="sql">${esc(g.q||s.q)}</div>`:''}${typeof planBox==='function'?planBox(s,g):''}
 ${LIVE&&!ARCH?pathHtml(s.pid):''}<div class="acts"><button class="btn pri" data-svopen="1" data-svfollow="${s.pid}" title="${L('web.sv_follow_title')}">${L('web.sv_follow')}</button><button class="btn" data-unsel="1">${L('web.q_6')}</button><button class="btn" data-step="-1">${L('web.q_7')}</button><button class="btn" data-step="1">${L('web.q_8')}</button></div>
 <h3>${L('web.q_9')} ${dur(sum)}</h3><div class="rows">${bars||`<p class="muted">${L('web.q_5')}</p>`}</div>
 <h3>${L('web.q_10')}</h3><div>${lg.join('')}</div><h3>${L('web.q_11')}</h3>${list}`}
function paneNode(){if(selNode&&selNode.startsWith('rp:'))return paneRepl(selNode);if(selNode&&selNode.startsWith('u:')&&nodeOf(selNode))return paneUser(nodeOf(selNode));if(!selNode)return `${userList()}<h2>${L('web.paneNode_4')}</h2><p class="muted">${L('web.paneNode_5')}</p><div class="rows">${N.filter(n=>n.lvl>0).map(n=>`<button class="it nd" data-node="${n.id}"><span class="p">${nodeDot(n)}</span><span class="m"><span>${esc(n.n)}</span></span><span class="t">${n.lvl>=2?L('web.paneNode'):L('web.paneNode_2')}</span></button>`).join('')||`<p class="muted">${L('web.paneNode_3')}</p>`}</div>`;
 const n=nodeOf(selNode),i=NI[n.id],cur=hist.length?avgC(T,12)[i]:0;const ppl=S.filter(s=>{const g=s.segs[s.cur];return g&&g.act&&g.n===n.id}).map(s=>{const g=s.segs[s.cur];return `<button class="it" data-pid="${s.pid}"><span class="p">${s.pid}</span><span class="m"><span>${esc(g.itx?'idle in transaction':g.ev)}</span><span>${esc(s.app)}</span></span><span class="t">${dur(T-g.a)}</span></button>`}).join('');
 return `<h2>${esc(n.n)} <small>${esc(R[RI[n.r]].n)}</small></h2><p>${esc(n.d)}</p>${nodeWhy(n)}
 ${liveFlow()&&n.src!=='rate'?flowHtml(n.id):''}<h3>${L('web.g_10')}</h3><p>${n.src==='rate'?esc(fmtRate(n.id,cur)):cur.toFixed(1)+L('web.m')} ${L('web.g_11')} ${n.src==='rate'?esc(fmtRate(n.id,med(i))):med(i).toFixed(1)+L('web.m')}</p>
 <h3>${L('web.g_12')}</h3><div class="rows">${n.ev.map(e=>`<div>${esc(e)}</div>`).join('')}</div>
 ${n.events&&n.events.length?`<details><summary class="muted">${L('web.g_7',{length:n.events.length})}</summary><div class="rows">${n.events.map(e=>`<div><b>${esc(e.ev)}</b>${e.desc?` <span class="muted">${esc(e.desc)}</span>`:''}</div>`).join('')}</div></details>`:''}
 <h3>${L('web.g_13')}</h3><p><span class="src" style="border-color:${COV[n.cov][1]}">${COV[n.cov][0]}</span> <span class="muted">${esc(n.covNote||COV[n.cov][2])}</span></p>
 ${n.src==='rate'?'':`<h3>${L('web.g_9')}</h3>${ppl||`<p class="muted">${L('web.g_8')}</p>`}`}
 ${n.auto&&LIVE?`<h3>${L('web.an_title')}</h3><p class="muted"><small>${L('web.an_note',{m:15})}</small></p>${ROLE==='admin'?`<div class="acts"><button class="btn" data-autodel="${esc(n.id)}"${ppl?' disabled':''}>${L('web.an_del')}</button></div>${ppl?`<p class="muted"><small>${L('web.an_busy')}</small></p>`:''}`:''}`:''}`}
document.addEventListener('click',async e=>{const b=e.target.closest('[data-autodel]');if(!b)return;const id=b.dataset.autodel;
 if(!await askOk(L('web.an_q'),L('web.ask_del')))return;
 AFORGOT.add(id);// before the request: the server's new catalog may arrive first
 const r=await fetch('/api/catalog/forget?instance='+encodeURIComponent(curInst()||''),{method:'POST',headers:{'content-type':'application/json'},body:JSON.stringify({id})}).catch(()=>null);
 if(r&&r.ok){selNode=null;note(L('web.an_done'),'info');pane()}else{AFORGOT.delete(id);note(L(r&&r.status===409?'web.an_busy':'web.an_fail'),'error')}});
/* health: replication, slots, wraparound, xmin holders (the server reads them every 10 s) */
let HEALTH=null;
function healthTab(){const t=$('tabH');if(!t)return;const w=HEALTH?HEALTH.warnings:[];t.classList.toggle('hw-crit',w.some(x=>x.level==='critical'));t.classList.toggle('hw-warn',w.length>0&&!w.some(x=>x.level==='critical'))}
const hbarL=(f,lvl)=>`<span class="hb"><i style="width:${Math.max(2,Math.min(100,f*100)).toFixed(1)}%;background:var(--${lvl})"></i></span>`;
const lagLvl=ms=>{const l=CR().repl_lag;return ms==null?'faint':ms<l.warn*1000?'ok':ms<l.crit*1000?'warn':'crit'};
const msTxt=ms=>ms==null?'–':dur(ms/1000);
/* replication strip under the map: this server, its standbys (or its primary) and the lag between them.
   The server reads replication every 10 s; the small chart keeps the last 5 minutes of replay lag. */
const RLH={};
const rkey=r=>r.application_name||r.client_addr||String(r.pid);
function replIn(h){if(!h)return;const t=h.ts_ms,push=(k,ms,b)=>{const a=RLH[k]=RLH[k]||[];if(a.length&&a[a.length-1].t===t)return;a.push({t,ms,b});while(a.length&&a[0].t<t-300e3)a.shift()};
 h.replicas.forEach(r=>push(rkey(r),r.replay_lag_ms,r.replay_lag_bytes));if(h.recovery)push('@self',h.recovery.last_replay_age_ms,h.recovery.replay_backlog_bytes);replNodes()}
/* replication as map nodes, in a column of its own ("Replication links") right of the engine areas:
   upstream (the primary, publishers) above this server, standbys, subscribers and unused slots below. */
let RP=[];
function replNodes(){const h=HEALTH,out=[];{const w=N.find(n=>n.id==='b.wrcv'),hd=!(LIVE&&h&&h.in_recovery);if(w&&w.hide!==hd){w.hide=hd;renumber();relayout=true}}
 if(LIVE&&h){const ci=(INSTS||[]).find(x=>x.name===curInst()),meName=(ci&&typeof dispName==='function'?dispName(ci):curInst())||($('inst').textContent||'').split(' · ')[0];
  const subs=h.subscriptions||[],idle=h.slots.filter(x=>!x.active);
  if(h.replicas.length||h.recovery||subs.length||idle.length){
   if(h.in_recovery&&h.recovery){const r=h.recovery,bad=r.streams&&r.receiver_status!=='streaming';
    out.push({k:'up',up:1,t:L('web.hl_role_p'),s:window.SHOW_ADDR?`${r.sender_host||'–'}${r.sender_port?':'+r.sender_port:''}`:'',kind:'physical',lvl:bad?'crit':r.replay_backlog_bytes>0?lagLvl(r.last_replay_age_ms):'ok',v:r.replay_backlog_bytes>0?msTxt(r.last_replay_age_ms):L('web.rp_caught'),rl:'@self',dead:bad,r})}
   subs.forEach(x=>{const lv=!x.enabled||x.pid==null?'crit':lagLvl(x.last_msg_age_ms);
    out.push({k:'pub:'+x.name,up:1,kind:'logical',t:x.name,s:`${L('web.rp_pub')}${window.SHOW_ADDR?` · ${x.host||'–'}${x.port?':'+x.port:''}`:''}`,lvl:lv,v:x.enabled?msTxt(x.last_msg_age_ms):L('web.rp_off'),dead:lv==='crit',o:x})});
   out.push({k:'me',me:1,t:meName||(h.in_recovery?L('web.hl_role_s'):L('web.hl_role_p')),s:h.in_recovery?L('web.hl_role_s'):L('web.hl_role_p'),lvl:'ok',v:''});
   h.replicas.forEach(r=>{const lv=r.state==='streaming'?lagLvl(r.replay_lag_ms):'crit',lg=r.kind==='logical';
    out.push({k:'r:'+rkey(r),kind:lg?'logical':'physical',t:r.application_name||'walreceiver',s:`${lg?L('web.rp_sub'):L('web.hl_role_s')}${window.SHOW_ADDR?' · '+(r.client_addr||'local'):''} · ${r.sync_state}`,lvl:lv,v:r.replay_lag_ms==null&&r.state==='streaming'?L('web.rp_caught'):msTxt(r.replay_lag_ms),rl:rkey(r),dead:r.state!=='streaming',r})});
   idle.forEach(x=>out.push({k:'slot:'+x.name,kind:x.kind==='logical'?'logical':'physical',t:x.name,s:`${L('web.rp_slot')} · ${L('web.hl_inactive')}`,lvl:'warn',v:fmtB(x.retained_bytes),dead:true,o:x}))}}
 const sig=out.map(n=>n.k).join('|');if(sig!==RP.map(n=>n.k).join('|')){RP=out;relayout=true}else RP.forEach((n,i)=>Object.assign(n,out[i],{x:n.x,y:n.y,w:n.w,h:n.h}));
 if(selNode&&selNode.startsWith('rp:')&&SCREEN==='n')pane()}
/* the replication lane under the background processes: upstream → this server → standbys/subscribers,
   each link with its lag (and the last 5 minutes of it); WAL sender above feeds this server's standbys */
const rpLag=n=>{const b=n.r?(n.r.replay_lag_bytes!=null?n.r.replay_lag_bytes:n.r.replay_backlog_bytes):null;const tail=b>0?' · '+fmtB(b):'';return n.r||n.k==='up'?`${n.v===L('web.rp_caught')?n.v:(n.k==='up'?L('web.hl_last'):L('web.hl_lag'))+' '+n.v}${n.v===L('web.rp_caught')?'':tail}`:n.k.startsWith('pub:')?`${L('web.rp_msg')} ${n.v}`:`${L('web.hl_kept')} ${n.v}`};
function drawRepl(c,clock){if(!RP.length||RP[0].x==null)return;const me=RP.find(n=>n.me),lc=l=>C[l==='faint'?'mute':l]||C.mute,F='Geist,"Noto Sans KR",system-ui';
 const x=gx0+4,y=rpY-44,x2=W-20,y2=rpY+RROWS*rpStep+2;
 c.setLineDash([4,4]);rr(c,x,y,x2-x,y2-y,14);c.fillStyle=al(C.surface2,.4);c.fill();c.strokeStyle=al(C.mute,.35);c.lineWidth=1;c.stroke();c.setLineDash([]);
 c.font=`600 12px ${F}`;c.textBaseline='top';c.textAlign='left';c.fillStyle=RP.some(n=>n.lvl==='crit')?C.crit:C.mute;c.fillText(L('web.rp_region'),x+12,y+8);
 // the process doing it: WAL sender (to this server's standbys) or, on a standby, the WAL receiver
 const pr=me&&!GM?(RP.some(n=>n.up&&n.k==='up')?nodeOf('b.wrcv'):RP.some(n=>!n.up&&!n.me)?nodeOf('b.wsnd'):null):null;
 if(pr&&!pr.hide){c.beginPath();c.moveTo(pr.cx,pr.y+pr.h);c.bezierCurveTo(pr.cx,pr.y+pr.h+40,me.x+me.w/2,me.y-50,me.x+me.w/2,me.y);c.strokeStyle=al(C.mute,.5);c.setLineDash([2,4]);c.lineWidth=1.2;c.stroke();c.setLineDash([])}
 const pill=(px,py,t,col)=>{c.font=`600 12px ${F}`;const w=c.measureText(t).width+14;rr(c,px-w/2,py-10,w,20,10);c.fillStyle=C.surface;c.fill();c.strokeStyle=al(col,.7);c.lineWidth=1;c.stroke();c.fillStyle=col;c.textAlign='center';c.textBaseline='middle';c.fillText(t,px,py)};
 // branches, left to right like a mind map: upstream → this server → standbys, subscribers, slots
 RP.forEach(n=>{if(n.me)return;const A=n.up?n:me,B=n.up?me:n,col=lc(n.lvl),q0=[A.x+A.w,A.y+A.h/2],q3=[B.x,B.y+B.h/2],mx0=(q0[0]+q3[0])/2,c1=[mx0,q0[1]],c2=[mx0,q3[1]];
  c.beginPath();c.moveTo(...q0);c.bezierCurveTo(...c1,...c2,...q3);c.strokeStyle=al(col,n.dead?.55:.85);c.lineWidth=n.lvl==='crit'||n.lvl==='warn'?2.4:1.8;c.setLineDash(n.dead?[4,4]:[]);c.stroke();c.setLineDash([]);
  const at=t=>{const u=1-t;return[u*u*u*q0[0]+3*u*u*t*c1[0]+3*u*t*t*c2[0]+t*t*t*q3[0],u*u*u*q0[1]+3*u*u*t*c1[1]+3*u*t*t*c2[1]+t*t*t*q3[1]]};
  if(!n.dead&&!RM)for(let j=0;j<3;j++){const [px,py]=at(((clock||0)*.4+j/3)%1);c.beginPath();c.arc(px,py,2.3,0,7);c.fillStyle=col;c.fill()}
  // the lag on the branch, near the child end so fanned branches do not overlap
  const [mx,my]=at(.5),lag=rpLag(n);n.pl=[mx,my,lag,n.lvl==='ok'||n.lvl==='faint'?C.ink:col];
  const a=n.rl?RLH[n.rl]||[]:[];if(a.length>1&&rpStep>=50){const sw=70,mxv=Math.max(1000,...a.map(p=>p.ms||0)),t1=a[a.length-1].t,X0=mx-sw/2,Y0=my+12;c.beginPath();a.forEach((p,i)=>{const px=X0+sw-(t1-p.t)/300e3*sw,py=Y0+9-(p.ms||0)/mxv*9;i?c.lineTo(px,py):c.moveTo(px,py)});c.strokeStyle=al(col,.8);c.lineWidth=1.2;c.stroke()}});
 RP.forEach(n=>{const on=selNode==='rp:'+n.k,col=n.me?C.sel:lc(n.lvl),hot=n.lvl==='crit'||n.lvl==='warn';
  rr(c,n.x,n.y,n.w,n.h,10);c.fillStyle=C.node;c.fill();c.lineWidth=on?2:1;c.strokeStyle=on?C.sel:hot?col:C.line;c.setLineDash(n.dead&&!n.me?[4,3]:[]);c.stroke();c.setLineDash([]);
  c.fillStyle=col;rr(c,n.x,n.y,4,n.h,[10,0,0,10]);c.fill();
  const fit=(t,room)=>{if(c.measureText(t).width<=room)return t;while(t.length>1&&c.measureText(t+'…').width>room)t=t.slice(0,-1);return t+'…'};
  c.textAlign='left';c.textBaseline='middle';let bw=0;{const bg=[];if(n.me)bg.push(['This',C.sel,'#fff']);if(n.kind)bg.push([n.kind==='logical'?'Logical':'Physical',null,n.kind==='logical'?C.warn:C.mute]);c.font=`700 10px ${F}`;let bx=n.x+n.w-8;bg.forEach(([t,fill,ink])=>{const w=c.measureText(t).width+12,by=n.y+6;bx-=w;rr(c,bx,by,w,16,8);if(fill){c.fillStyle=fill;c.fill()}else{c.strokeStyle=al(ink,.8);c.lineWidth=1;c.stroke()}c.fillStyle=fill?ink:ink;c.textAlign='center';c.textBaseline='middle';c.fillText(t,bx+w/2,by+8.5);bx-=4});c.textAlign='left';bw=n.x+n.w-8-bx}c.font=`600 13px ${F}`;c.fillStyle=C.ink;c.fillText(fit(n.t,n.w-22-bw),n.x+12,n.h>=34?n.y+14:n.y+n.h/2);
  if(n.h>=34){c.font=`400 11px ${F}`;c.fillStyle=C.mute;c.fillText(fit(n.s,n.w-22),n.x+12,n.y+n.h-11)}})
 RP.forEach(n=>{if(n.pl&&!n.me)pill(...n.pl)})}
const rpAt=(x,y)=>RP.find(n=>n.x!=null&&x>=n.x&&x<=n.x+n.w&&y>=n.y&&y<=n.y+n.h);
function paneRepl(k){const n=RP.find(q=>'rp:'+q.k===k),h=HEALTH;if(!n)return `<h2>${L('web.rp_region')}</h2><p class="muted">${L('web.rp_gone')}</p>`;
 const row=(a,b)=>b==null||b===''?'':`<tr><td>${a}</td><td>${b}</td></tr>`;let t=n.kind&&!n.r?row(L('web.rp_kind'),n.kind==='logical'?L('web.rp_logical'):L('web.rp_physical')):'';
 if(n.me)t=row(L('web.rp_role'),h.in_recovery?L('web.hl_role_s'):L('web.hl_role_p'))+row(L('web.rp_down'),String(h.replicas.length))+row(L('web.rp_pubs'),String((h.subscriptions||[]).length));
 else if(n.r&&n.k==='up'){const r=n.r;t=(n.s?row(L('web.rp_host'),esc(n.s)):'')+row(L('web.rp_recv'),esc(r.receiver_status))+row(L('web.hl_last'),msTxt(r.last_replay_age_ms))+row(L('web.hl_backlog'),fmtB(r.replay_backlog_bytes))+(r.replay_paused?row(L('web.hl_paused'),'✓'):'')}
 else if(n.r){const r=n.r;t=(window.SHOW_ADDR?row(L('web.rp_addr'),esc(r.client_addr||'local')):'')+row(L('web.rp_state'),esc(r.state))+row(L('web.rp_sync'),esc(r.sync_state))+row(L('web.rp_kind'),r.kind==='logical'?L('web.rp_logical'):L('web.rp_physical'))+(r.slot_name?row(L('web.rp_slot'),esc(r.slot_name)):'')
  +row(L('web.rp_wlag'),msTxt(r.write_lag_ms))+row(L('web.rp_flag'),msTxt(r.flush_lag_ms))+row(L('web.hl_lag'),msTxt(r.replay_lag_ms))+row(L('web.rp_sent'),fmtB(r.sent_lag_bytes))+row(L('web.hl_backlog'),fmtB(r.replay_lag_bytes))}
 else if(n.o&&n.k.startsWith('pub:')){const x=n.o;t=(window.SHOW_ADDR?row(L('web.rp_host'),esc(`${x.host||'–'}${x.port?':'+x.port:''}`)):'')+row(L('web.rp_state'),x.enabled?(x.pid!=null?L('web.rp_on'):L('web.rp_noworker')):L('web.rp_off'))+row(L('web.rp_msg'),msTxt(x.last_msg_age_ms))+row(L('web.rp_err'),x.errors!=null?String(x.errors):'')}
 else if(n.o){const x=n.o;t=row(L('web.rp_kind'),esc(x.kind))+row(L('web.rp_db'),esc(x.database||''))+row(L('web.hl_kept'),fmtB(x.retained_bytes))+row(L('web.rp_wal'),esc(x.wal_status||''))+(x.inactive_since_ms?row(L('web.hl_inactive'),dur((Date.now()-x.inactive_since_ms)/1000)):'')}
 const age=Math.max(0,(Date.now()-(skew||0)-h.ts_ms)/1000);
 return `<h2>${esc(n.t)} <small>${L('web.rp_region')}</small></h2><p class="muted">${esc(n.s)}</p><div class="ev"><table>${t}</table></div><p class="muted">${L('web.hl_at',{v:dur(age)})} · ${L('web.rp_hint')}</p><div class="acts"><button class="btn" data-tab="h">${L('web.rp_more')}</button></div>`}
/* who a session is: database · role · client address */
const whoTxt=s=>[s.db&&`DB ${s.db}`,s.usr&&`${L('web.db_user')} ${s.usr}`,window.SHOW_ADDR&&s.addr&&`${L('web.db_from')} ${s.addr}`].filter(Boolean).join(' · ');
/* every database of the cluster (GET /api/dbstats): one connection visits them in turn; rates are
   the difference between the oldest and the newest round kept */
let DBS=null,dbsAt=0,DBSEL='';
function loadDbs(force){if(!LIVE||(!force&&Date.now()-dbsAt<15e3))return;dbsAt=Date.now();fetch('/api/dbstats?instance='+encodeURIComponent(curInst()||'')).then(r=>r.ok?r.json():null).then(j=>{if(!j)return;DBS=j;if(SCREEN==='d')pane()}).catch(()=>{})}
setInterval(()=>{if(SCREEN==='d')loadDbs()},15e3);
function dbsHtml(){loadDbs();const d=DBS;if(!d||!d.newest)return `<h3>${L('web.db_title')}</h3><p class="muted">${d&&d.error?esc(d.error):L('web.db_wait',{v:d?d.every_secs:60})}</p>`;
 const n=d.newest,o=d.oldest,dt=o?(n.ts_ms-o.ts_ms)/1000:0,ob=o?Object.fromEntries(o.dbs.map(x=>[x.oid,x])):{},rate=(a,b)=>dt>0&&b!=null?Math.max(0,(a-b)/dt):null,dl=(a,b)=>o&&b!=null?Math.max(0,a-b):null;
 // the older round is a baseline only while the counters were not reset in between: a new
 // stats_reset, or counters that went down (a crash or an immediate restart drops them with no reset time)
 const base=x=>{const p=ob[x.oid];return p&&(p.stats_reset_ms||0)===(x.stats_reset_ms||0)&&['commits','rollbacks','blks_hit','blks_read','tup_returned'].every(k=>(x[k]||0)>=(p[k]||0))?p:null};
 const num=v=>v==null?'–':v>=100?Math.round(v).toLocaleString():v.toFixed(1);
 const det=Object.fromEntries(n.detail.map(x=>[x.oid,x]));
 const rows=n.dbs.map(x=>{const p=base(x),tps=p?rate(x.commits+x.rollbacks,p.commits+p.rollbacks):null,rb=p&&dl(x.commits+x.rollbacks,p.commits+p.rollbacks)?dl(x.rollbacks,p.rollbacks)/dl(x.commits+x.rollbacks,p.commits+p.rollbacks):null;
  const hr=p?(()=>{const h=dl(x.blks_hit,p.blks_hit),r=dl(x.blks_read,p.blks_read);return h+r>0?h/(h+r):null})():(x.blks_hit+x.blks_read>0?x.blks_hit/(x.blks_hit+x.blks_read):null);
  const tmp=p?dl(x.temp_bytes,p.temp_bytes):null,dlk=p?dl(x.deadlocks,p.deadlocks):null,cf=p?dl(x.conflicts,p.conflicts):null,e=det[x.oid]||{};
  const ext=(e.extensions||[]).filter(z=>z!=='plpgsql');
  return `<tr${DBSEL==x.oid?' class="on"':''} data-dbsel="${x.oid}"><td><b>${esc(x.name)}</b><br><small class="muted">${fmtB(x.size_bytes)} · ${L('web.db_conn',{v:x.backends})}</small>${ext.length?`<br>${ext.map(z=>`<span class="chip${z==='pg_stat_statements'?' ok':''}">${esc(z)}</span>`).join(' ')}`:''}${e.error?`<br><small style="color:var(--crit)">${esc(e.error)}</small>`:''}</td>
   <td class="num">${num(tps)}</td><td class="num">${rb==null?'–':(rb*100).toFixed(1)+'%'}</td><td class="num"${hr!=null&&hr<.9?' style="color:var(--warn)"':''}>${hr==null?'–':(hr*100).toFixed(1)+'%'}</td><td class="num">${tmp==null?'–':fmtB(tmp)}</td><td class="num"${dlk?' style="color:var(--crit)"':''}>${dlk??'–'}</td>${n.in_recovery?`<td class="num"${cf?' style="color:var(--warn)"':''}>${cf??'–'}</td>`:''}</tr>`}).join('');
 const span=o?L('web.db_span',{v:dur(dt)}):L('web.db_first');
 // what stands out, per database, over the kept window (totals since the last reset before a second round)
 const fnd=[],D=(x,p,k)=>p?Math.max(0,(x[k]||0)-(p[k]||0)):(x[k]||0);
 const anal=x=>{const p=base(x),tx=D(x,p,'commits')+D(x,p,'rollbacks'),st=D(x,p,'session_time_ms'),ret=D(x,p,'tup_returned'),fet=D(x,p,'tup_fetched'),h=D(x,p,'blks_hit'),r=D(x,p,'blks_read');
  return{tx,rb:tx?D(x,p,'rollbacks')/tx:null,act:st?D(x,p,'active_time_ms')/st:null,itx:st?D(x,p,'idle_tx_time_ms')/st:null,eff:ret?fet/ret:null,ret,hit:h+r?h/(h+r):null,rd:r,tmp:D(x,p,'temp_bytes'),tf:D(x,p,'temp_files'),dl:D(x,p,'deadlocks'),cf:D(x,p,'conflicts'),
   ab:D(x,p,'sessions_abandoned'),fa:D(x,p,'sessions_fatal'),ki:D(x,p,'sessions_killed'),ss:D(x,p,'sessions'),ins:D(x,p,'tup_inserted'),upd:D(x,p,'tup_updated'),del:D(x,p,'tup_deleted'),win:p?dt:null}};
 n.dbs.forEach(x=>{const a=anal(x),nm=esc(x.name),f=(lv,k,v)=>fnd.push([lv,`<b>${nm}</b> · ${L(`web.dbf_${k}`,v)}`]);
  if(x.checksum_failures>0)f('crit','cks',{v:x.checksum_failures});
  if(a.dl>0)f('crit','dl',{v:a.dl});
  if(a.rb!=null&&a.tx>=50&&a.rb>=.05)f('warn','rb',{v:(a.rb*100).toFixed(1)});
  if(a.hit!=null&&a.rd>=1000&&a.hit<.9)f('warn','hit',{v:(a.hit*100).toFixed(1)});
  if(a.tmp>=100*1048576)f('warn','tmp',{v:fmtB(a.tmp),n:a.tf});
  if(a.itx!=null&&a.itx>=.1)f('warn','itx',{v:Math.round(a.itx*100)});
  if(a.fa+a.ki>0)f('warn','end',{f:a.fa,k:a.ki});
  if(a.ab>0)f('info','ab',{v:a.ab});
  if(a.eff!=null&&a.ret>=1e6&&a.eff<.01)f('info','eff',{v:(a.eff*100).toFixed(2),r:Math.round(a.ret).toLocaleString()});
  if(n.in_recovery&&a.cf>0)f('warn','cf',{v:a.cf})});
 const fhtml=`<div class="dbf">${fnd.length?fnd.sort((p,q)=>({crit:0,warn:1,info:2}[p[0]]-{crit:0,warn:1,info:2}[q[0]])).map(([lv,t])=>`<p><i class="hw-dot ${lv}"></i>${t}</p>`).join(''):`<p class="muted">${o?L('web.dbf_none'):L('web.dbf_wait')}</p>`}</div>`;
 const sx=DBSEL&&n.dbs.find(x=>x.oid==DBSEL);let sel='';
 if(sx){const a=anal(sx),pc=v=>v==null?'–':(v*100).toFixed(1)+'%',ps=v=>a.win?num(v/a.win)+'/s':Math.round(v).toLocaleString(),row=(k,v)=>`<tr><td>${k}</td><td class="num">${v}</td></tr>`;
  sel=`<h3>${esc(sx.name)} <small class="muted">${a.win?L('web.db_span',{v:dur(a.win)}):L('web.dbd_total',{v:sx.stats_reset_ms?fmtDate(sx.stats_reset_ms):'–'})}</small></h3><div class="ev dbt"><table>
   ${row(L('web.dbd_act'),pc(a.act))}${row(L('web.dbd_itx'),pc(a.itx))}${row(L('web.dbd_sess'),a.ss!=null?Math.round(a.ss).toLocaleString():'–')}${row(L('web.dbd_end'),`${a.ab} / ${a.fa} / ${a.ki}`)}
   ${row(L('web.dbd_eff'),pc(a.eff))}${row(L('web.dbd_ins'),ps(a.ins))}${row(L('web.dbd_upd'),ps(a.upd))}${row(L('web.dbd_del'),ps(a.del))}
   ${row(L('web.db_tmp'),`${fmtB(a.tmp)} · ${a.tf}${L('web.dbd_files')}`)}${row(L('web.dbd_cks'),sx.checksum_failures==null?L('web.dbd_cks_off'):sx.checksum_failures)}
   ${n.in_recovery?row(L('web.db_cf'),`${sx.conf_lock}/${sx.conf_snapshot}/${sx.conf_bufferpin}/${sx.conf_deadlock}/${sx.conf_tablespace}`):''}${row(L('web.dbd_reset'),sx.stats_reset_ms?fmtDate(sx.stats_reset_ms):'–')}</table></div>`}
 let out=`<h3>${L('web.db_title')} <small class="muted">${span}</small></h3>${fhtml}<div class="ev dbt"><table><tr><th>DB</th><th>${L('web.db_tps')}</th><th>${L('web.db_rb')}</th><th>${L('web.db_hit')}</th><th>${L('web.db_tmp')}</th><th>${L('web.db_dl')}</th>${n.in_recovery?`<th>${L('web.db_cf')}</th>`:''}</tr>${rows}</table></div>`;
 out+=sel;
 // tables: the busiest/most bloated across databases, or of the selected one
 const ot={};if(o)o.detail.forEach(x=>x.tables.forEach(t=>ot[x.oid+'.'+t.relid]=t));
 const tb=[];n.detail.forEach(x=>{if(DBSEL&&DBSEL!=x.oid)return;x.tables.forEach(t=>tb.push([x,t]))});
 const score=([x,t])=>t.n_dead/(t.n_live+t.n_dead+1)*3+Math.log10(1+t.n_dead)+Math.log10(1+(t.seq_tup_read))*.3;
 const trs=tb.sort((a,b)=>score(b)-score(a)).slice(0,15).map(([x,t])=>{const p=ot[x.oid+'.'+t.relid],dr=t.n_dead/Math.max(1,t.n_live+t.n_dead),sq=p?rate(t.seq_scan,p.seq_scan):null,ch=p?rate(t.ins+t.upd+t.del,p.ins+p.upd+p.del):null;
  return `<tr><td><b>${esc(t.name)}</b><br><small class="muted">${esc(x.name)}.${esc(t.schema)} · ${fmtB(t.est_bytes)}</small></td><td class="num">${num(t.n_live)}</td><td class="num"${dr>=.2?` style="color:var(--${dr>=.5?'crit':'warn'})"`:''}>${num(t.n_dead)}<br><small>${(dr*100).toFixed(0)}%</small></td><td class="num">${sq==null?num(t.seq_scan):num(sq)+'/s'}</td><td class="num">${ch==null?'–':num(ch)+'/s'}</td><td class="num"><small>${t.last_vacuum_ms?dur((Date.now()-t.last_vacuum_ms)/1000):L('web.db_never')}</small></td></tr>`}).join('');
 out+=`<h3>${L('web.db_tables')} ${DBSEL?`<small class="muted">${esc((n.dbs.find(x=>x.oid==DBSEL)||{}).name||'')} · <a href="#" data-dbsel="">${L('web.db_all')}</a></small>`:`<small class="muted">${L('web.db_pick')}</small>`}</h3>${trs?`<div class="ev dbt"><table><tr><th>${L('web.db_table')}</th><th>${L('web.db_live')}</th><th>${L('web.db_dead')}</th><th>${o?L('web.db_seq_r'):L('web.db_seq')}</th><th>${L('web.db_chg')}</th><th>${L('web.db_vac')}</th></tr>${trs}</table></div>`:`<p class="muted">–</p>`}`;
 const ui=[];n.detail.forEach(x=>{if(DBSEL&&DBSEL!=x.oid)return;x.unused_indexes.forEach(i=>ui.push([x,i]))});
 if(ui.length)out+=`<h3>${L('web.db_unused')}</h3><div class="ev dbt"><table>${ui.sort((a,b)=>b[1].est_bytes-a[1].est_bytes).slice(0,10).map(([x,i])=>`<tr><td><b>${esc(i.name)}</b><br><small class="muted">${esc(x.name)}.${esc(i.schema)}.${esc(i.table)}</small></td><td class="num">${fmtB(i.est_bytes)}</td></tr>`).join('')}</table></div>`;
 return out+`<p class="muted"><small>${L('web.db_note',{n:d.rounds,k:Math.round(d.bytes/1024),m:d.max_kb,s:d.keep_secs,e:d.every_secs,t:n.took_ms})}</small></p>`}
document.addEventListener('click',e=>{const b=e.target.closest('[data-dbsel]');if(!b)return;e.preventDefault();DBSEL=b.dataset.dbsel===DBSEL?'':b.dataset.dbsel;pane()});
/* health check: slow-building risks, one section per check, each with the level of its warnings */
const HSEC={xid:k=>k==='xid_age'||k==='mxid_age',vac:k=>k.startsWith('xmin:')||k.startsWith('slot_xmin:'),rep:k=>/^(slot|replica|standby|sub|sub_err):/.test(k),arch:k=>k==='archiver',obj:k=>k==='invalid_idx'||k.startsWith('seq:'),slru:k=>k.startsWith('slru:')};
function hSec(h,id,title,body,note){const ws=h.warnings.filter(w=>HSEC[id](w.key)),lv=ws.some(w=>w.level==='critical')?'crit':ws.length?'warn':'ok';
 return `<section class="hsec"><h3><i class="hw-dot ${lv}"></i>${title}<small class="muted">${L(`web.hk_${lv}`)}</small></h3>${note?`<p class="muted"><small>${note}</small></p>`:''}${body}</section>`}
const mio=v=>v==null?'–':v>=1e6?(v/1e6).toFixed(v>=1e8?0:1)+'M':Math.round(v).toLocaleString();
function paneHealth(){if(!LIVE)return `<h2>${L('web.hl')}</h2><p class="muted">${L('web.hl_demo')}</p>`;const h=HEALTH;
 if(!h)return `<h2>${L('web.hl')}</h2><p class="muted">${L('web.hl_wait')}</p>`;
 const age=Math.max(0,(Date.now()-(skew||0)-h.ts_ms)/1000),WR=2**31;
 const sv=LASTSV&&!(mode!=='live'||ARCH)?LASTSV:null;
 const now=sv?`<button class="hnow" data-tab="s" style="--sc:${SK[sv.k]||SK.idle}"><span class="sb2">${SKL[sv.k]||''}</span><b>${esc(sv.name||sv.h||'')}</b><small>${L('web.hl_now_n')}</small></button>`:'';
 const warns=h.warnings.length?h.warnings.map(w=>`<div class="hw ${w.level==='critical'?'crit':'warn'}"><b>${esc(w.title)}</b><span>${esc(w.detail)}</span></div>`).join(''):`<div class="hw ok"><b>${L('web.hl_ok')}</b></div>`;
 // 1. transaction ID wraparound: distance to 2^31, with the point where autovacuum is forced
 const fz=h.freeze_max_age||2e8,tick=`<b class="tk" style="left:${(fz/WR*100).toFixed(1)}%"></b>`;
 const bar=a=>{const f=a/WR;return `<span class="hb hbx"><i style="width:${Math.max(1,Math.min(100,f*100)).toFixed(1)}%;background:var(--${f>=.75?'crit':f>=.5?'warn':a>=fz?'idle':'ok'})"></i>${tick}</span>`};
 const dbx=h.databases.slice().sort((a,b)=>Math.max(b.xid_age,b.mxid_age)-Math.max(a.xid_age,a.mxid_age));
 let xid=dbx.length?`<div class="ev dbt"><table><tr><th>DB</th><th>XID</th><th>MXID</th><th>${L('web.hk_left')}</th><th></th></tr>${dbx.map(d=>{const m=Math.max(d.xid_age,d.mxid_age);return `<tr><td>${esc(d.database)}</td><td class="num">${mio(d.xid_age)}</td><td class="num">${mio(d.mxid_age)}</td><td class="num">${mio(WR-m)}</td><td>${bar(m)}</td></tr>`}).join('')}</table></div>`:'';
 const ot=h.old_tables||[],oe=h.objects_errors||[];
 // a list that could not be read says so instead of looking empty
 const oerr=k=>{const x=oe.filter(e=>e.kind===k||e.kind==='db');return x.length?`<p class="why">${L('web.hk_obj_err')} ${x.map(e=>`${esc(e.database)}: ${esc(e.error)}`).join(' · ')}</p>`:''};
 const oempty=(k,none)=>oerr(k)||`<p class="muted">${h.objects_ms?none:L('web.hk_wait')}</p>`;
 xid+=`<h4>${L('web.hk_tables')}</h4>`+(ot.length?`<div class="ev dbt"><table><tr><th>${L('web.db_table')}</th><th>XID</th><th>MXID</th><th>${L('web.hk_size')}</th><th>${L('web.db_vac')}</th></tr>${ot.map(t=>`<tr><td><b>${esc(t.name)}</b><br><small class="muted">${esc(t.database)}</small></td><td class="num"${t.xid_age>=fz?' style="color:var(--warn)"':''}>${mio(t.xid_age)}</td><td class="num">${mio(t.mxid_age)}</td><td class="num">${fmtB(t.bytes)}</td><td class="num"><small>${t.last_vacuum_ms?dur((Date.now()-t.last_vacuum_ms)/1000):L('web.db_never')}</small></td></tr>`).join('')}</table></div>`+oerr('freeze'):oempty('freeze',L('web.hk_none')));
 // 2. what keeps VACUUM from removing dead rows
 const xm=h.xmin_holders.filter(x=>x.xid_age>0);
 const vac=xm.length?`<div class="ev dbt"><table><tr><th>${L('web.hk_who')}</th><th>${L('web.hk_kind')}</th><th>XID</th><th>${L('web.hk_held')}</th></tr>${xm.map(x=>`<tr><td>${esc(x.who)}</td><td><small>${L(`web.hk_k_${x.kind}`)}</small></td><td class="num">${mio(x.xid_age)}</td><td class="num">${x.since_ms?dur((Date.now()-(skew||0)-x.since_ms)/1000):'–'}</td></tr>`).join('')}</table></div>`:`<p class="muted">${L('web.hk_none')}</p>`;
 // 3. replication: role, receiver, standbys, slots, subscriptions
 let rep=`<p><span class="tag"><i style="background:var(--${h.in_recovery?'idle':'ok'})"></i>${h.in_recovery?L('web.hl_role_s'):L('web.hl_role_p')}</span></p>`;
 if(h.recovery){const r=h.recovery,bad=r.streams&&r.receiver_status!=='streaming',caught=r.receiver_status==='streaming'&&!(r.replay_backlog_bytes>0);
  rep+=`<div class="hrow"><span>${L('web.hl_recv')}</span><b style="color:var(--${bad?'crit':'ok'})">${esc(r.receiver_status)}</b><small>${window.SHOW_ADDR?esc(r.sender_host||'')+(r.sender_port?':'+r.sender_port:''):''}</small></div>
  <div class="hrow"><span>${L('web.hl_backlog')}</span><b>${fmtB(r.replay_backlog_bytes)}</b></div>
  <div class="hrow"><span>${L('web.hl_last')}</span>${caught?`<b style="color:var(--ok)">${L('web.rp_caught')}</b><small>${L('web.hk_idle_src',{v:msTxt(r.last_replay_age_ms)})}</small>`:`<b style="color:var(--${lagLvl(r.last_replay_age_ms)})">${msTxt(r.last_replay_age_ms)}</b>`}${r.replay_paused?`<small style="color:var(--warn)">${L('web.hl_paused')}</small>`:''}</div>`}
 if(h.replicas.length)rep+=`<div class="ev dbt"><table><tr><th>${L('web.hk_peer')}</th><th>${L('web.rp_state')}</th><th>${L('web.hl_lag')}</th><th>${L('web.hl_backlog')}</th></tr>${h.replicas.map(r=>`<tr><td><b>${esc(r.application_name||'walreceiver')}</b><br><small class="muted">${window.SHOW_ADDR?esc(r.client_addr||'local')+' · ':''}${r.kind==='logical'?L('web.rp_logical'):L('web.rp_physical')} · ${esc(r.sync_state)}</small></td><td><small>${esc(r.state)}</small></td><td class="num" style="color:var(--${lagLvl(r.replay_lag_ms)})">${r.replay_lag_ms==null&&r.state==='streaming'&&!(r.replay_lag_bytes>0)?L('web.rp_caught'):msTxt(r.replay_lag_ms)}</td><td class="num">${fmtB(r.replay_lag_bytes)}</td></tr>`).join('')}</table></div>`;
 else if(!h.in_recovery)rep+=`<p class="muted">${L('web.hl_norep')}</p>`;
 if(h.slots.length)rep+=`<h4>${L('web.hl_slots')}</h4><div class="ev dbt"><table><tr><th>${L('web.hk_slot')}</th><th>${L('web.rp_state')}</th><th>${L('web.hl_kept')}</th></tr>${h.slots.map(s=>`<tr><td><b>${esc(s.name)}</b><br><small class="muted">${esc(s.kind)}${s.database?' · '+esc(s.database):''}</small></td><td><small style="color:var(--${s.active?'ok':'warn'})">${s.active?L('web.hl_active'):L('web.hl_inactive')}${s.wal_status?' · '+esc(s.wal_status):''}</small></td><td class="num">${fmtB(s.retained_bytes)}</td></tr>`).join('')}</table></div>`;
 if((h.subscriptions||[]).length)rep+=`<h4>${L('web.hk_subs')}</h4><div class="ev dbt"><table><tr><th>${L('web.hk_sub')}</th><th>${L('web.rp_state')}</th><th>${L('web.rp_msg')}</th><th>${L('web.rp_err')}</th></tr>${h.subscriptions.map(x=>`<tr><td><b>${esc(x.name)}</b>${window.SHOW_ADDR&&x.host?`<br><small class="muted">${esc(x.host)}${x.port?':'+x.port:''}</small>`:''}</td><td><small style="color:var(--${!x.enabled?'warn':x.pid==null?'crit':'ok'})">${x.enabled?(x.pid!=null?L('web.rp_on'):L('web.rp_noworker')):L('web.rp_off')}</small></td><td class="num">${msTxt(x.last_msg_age_ms)}</td><td class="num"${x.errors>0?' style="color:var(--warn)"':''}>${x.errors??'–'}</td></tr>`).join('')}</table></div>`;
 // 4. WAL archiving
 const a=h.archiver;let arch;
 if(!a)arch=`<p class="muted">–</p>`;else if(a.mode==='off')arch=`<p class="muted">${L('web.hk_arch_off')}</p>`;
 else{const ago=t=>t?L('web.hk_ago',{v:dur((Date.now()-(skew||0)-t)/1000)}):'–';
  arch=`<div class="hrow"><span>archive_mode</span><b>${esc(a.mode)}</b></div><div class="hrow"><span>${L('web.hk_arch_ok')}</span><b>${ago(a.last_archived_ms)}</b><small>${a.archived_count.toLocaleString()}${L('web.hk_files')}</small></div>
  <div class="hrow"><span>${L('web.hk_arch_fail')}</span><b${a.failed_count?' style="color:var(--warn)"':''}>${a.failed_count.toLocaleString()}</b><small>${a.last_failed_ms?`${esc(a.last_failed_wal||'')} · ${ago(a.last_failed_ms)}`:''}</small></div>`}
 // 5. what can run out: sequences, invalid indexes
 const sq=h.sequences||[],ii=h.invalid_indexes||[];
 let obj=`<h4>${L('web.hk_seqs')}</h4>`+(sq.length?`<div class="ev dbt"><table><tr><th>${L('web.hk_seq')}</th><th>${L('web.hk_seq_v')}</th><th></th><th>%</th></tr>${sq.map(x=>`<tr><td><b>${esc(x.name)}</b><br><small class="muted">${esc(x.database)} · ${esc(x.data_type)}</small></td><td class="num"><small>${x.last_value.toLocaleString()} / ${x.max_value.toLocaleString()}</small></td><td>${hbarL(x.used,x.used>=.9?'crit':x.used>=.75?'warn':'ok')}</td><td class="num">${(x.used*100).toFixed(x.used<.01?2:0)}</td></tr>`).join('')}</table></div>`+oerr('seqs'):oempty('seqs',L('web.hk_noseq')))+(h.seq_unreadable>0?`<p class="muted"><small>${L('web.hk_seq_hidden',{n:h.seq_unreadable})}</small></p>`:'');
 obj+=`<h4>${L('web.hk_invalid')}</h4>`+(ii.length?`<div class="ev dbt"><table>${ii.map(x=>`<tr><td><b>${esc(x.name)}</b><br><small class="muted">${esc(x.database)} · ${esc(x.table)}</small></td></tr>`).join('')}</table></div>`+oerr('invalid'):oempty('invalid',L('web.hk_none')));
 // 6. SLRU caches with traffic
 const sl=h.slru.filter(x=>x.hit_per_s+x.read_per_s>0);
 const slru=sl.length?`<div class="ev dbt"><table><tr><th>SLRU</th><th>${L('web.hk_reads')}</th><th>${L('web.db_hit')}</th></tr>${sl.map(x=>`<tr><td>${esc(x.name)}</td><td class="num">${x.read_per_s.toFixed(1)}</td><td class="num"${x.hit_ratio!=null&&x.hit_ratio<.9?' style="color:var(--warn)"':''}>${x.hit_ratio==null?'–':(x.hit_ratio*100).toFixed(1)+'%'}</td></tr>`).join('')}</table></div>`:`<p class="muted">${L('web.hk_slru_idle')}</p>`;
 const ob=h.objects_ms?L('web.hk_obj_at',{v:dur(Math.max(0,(Date.now()-(skew||0)-h.objects_ms)/1000))}):'';
 return `<h2>${L('web.hl')} <small>${L('web.hl_at',{v:dur(age)})}</small></h2>${now}<h3>${L('web.hl_risk')}</h3><p class="muted"><small>${L('web.hl_risk_n')}</small></p>${warns}
 <div class="hgrid">${hSec(h,'xid',L('web.hk_xid'),xid,L('web.hk_xid_n',{f:mio(fz)})+(ob?' · '+ob:''))}
 ${hSec(h,'vac',L('web.hk_vac'),vac,L('web.hk_vac_n'))}
 ${hSec(h,'rep',L('web.hl_rep'),rep)}
 ${hSec(h,'arch',L('web.hk_arch'),arch,L('web.hk_arch_n'))}
 ${hSec(h,'obj',L('web.hk_obj'),obj,L('web.hk_obj_n')+(ob?' · '+ob:''))}
 ${hSec(h,'slru',L('web.hk_slru'),slru,L('web.hk_slru_n'))}</div>
 ${h.errors.length?`<h3>${L('web.hl_errors')}</h3>${h.errors.map(e=>`<p class="muted"><small>${esc(e)}</small></p>`).join('')}`:''}`}
/* the databases of the cluster: activity, findings, tables */
function paneDbs(){if(!LIVE)return `<h2>${L('web.db_title')}</h2><p class="muted">${L('web.hl_demo')}</p>`;return dbsHtml()}
/* ---------- several servers: chips in the header, an overview of all of them ---------- */
const OVPAL=['#3b82f6','#f59e0b','#10b981','#ec4899','#8b5cf6','#06b6d4','#ef4444','#84cc16'];
const VIEW_ALL=new URLSearchParams(location.search).get('view')==='all';
// the session view's "this moment on the engine map" for a time before the history kept in memory (stored history)
let JUMP=null;
let INSTS=[],OVH={};
const curInst=()=>new URLSearchParams(location.search).get('instance')||'';
const liveInsts=()=>INSTS.filter(x=>x.database!=='not_licensed');
const instColor=x=>{const i=INSTS.indexOf(x);return x.color||OVPAL[(i<0?0:i)%OVPAL.length]};
const instKey=x=>x.view?x.view.k:'none';
const dispName=x=>x.alias||x.name||x.label||'';
async function loadInsts(){const r=await fetch('/api/instances',{cache:'no-store'}).catch(()=>null);if(!r||!r.ok)return;INSTS=await r.json();
 INSTS.forEach(x=>{if(x.database==='not_licensed')return;
  // connected but no frames (extension not loaded, or the first seconds): not "fine" — the same as the server page's "no data"
  x.nodata=x.database==='up'&&x.state==='no_data'&&(!!x.collect_error||x.data_age_ms<0||x.data_age_ms>10000);
  const key='i:'+x.name,k=sevOf(key,{base:x.state==='idle'?'idle':'ok',lvl:x.level||0,why:rsNote(x),hold:x.hold_ms||30000,warn:x.warn,crit:x.critical,down:x.database==='down'||x.nodata});
  const dom=(x.state==='bottleneck'||x.state==='busy')&&x.primary_class;
  const big=x.database==='down'?L('web.el_9'):x.nodata?L('web.ov_nodata_live'):dom?domName(k,CLS[x.primary_class]||x.headline):(k==='busy'||k==='bad')?(sevWhy(key)||x.headline):(SHORT[k]||x.headline||'');
  x.view=steady(key,`${k}|${big}`,SEVR[k]??1,{k,big,ic:dom&&k!=='stale'?x.primary_class:k})});instChips()}
function instChips(){const el=$('instBar');if(!el)return;const ls=liveInsts();if(ls.length<2&&!VIEW_ALL){el.classList.add('hidden');return}el.classList.remove('hidden');
 const cur=VIEW_ALL?'*':(curInst()||ls[0].name);
 patch(el,`<a class="ic${cur==='*'?' on':''}" href="/?view=all"><i class="all"></i>${L('web.ov_all')}</a>`+ls.map(x=>`<a class="ic${cur===x.name?' on':''}" href="/?instance=${encodeURIComponent(x.name)}${SV.open?'&view=sess':''}" style="--ic:${instColor(x)}" title="${esc(x.headline||'')}"><i></i>${esc(dispName(x))}<s style="background:${SK[instKey(x)]}"></s></a>`).join(''))}
/* switching server keeps the screen: the same page (?go=), and in session analysis the same range.
   What belongs to one server only (a followed PID, a picked database) is left behind. */
document.addEventListener('click',e=>{const a=e.target.closest('#instBar a.ic');if(!a||e.button||e.metaKey||e.ctrlKey||e.shiftKey||e.altKey)return;
 const to=new URL(a.href).searchParams.get('instance');if(!to)return;e.preventDefault();
 const u=new URL(location.href);['instance','pid','at','sa','sb','settings'].forEach(k=>u.searchParams.delete(k));if(u.searchParams.get('view')==='all')u.searchParams.delete('view');
 u.searchParams.set('instance',to);
 if(SV.open)u.searchParams.delete('go');
 if(SV.open&&!SV.follow&&SV.sel.b>SV.sel.a){u.searchParams.set('sa',Math.round(SV.sel.a));u.searchParams.set('sb',Math.round(SV.sel.b))}
 location.href=u.pathname+u.search});
async function ovStart(){document.body.classList.add('ovm');$('stage').classList.add('hidden');$('ov').classList.remove('hidden');['viewSeg','kbtn','inst','tp'].forEach(i=>$(i).classList.add('hidden'));
 const me=await fetch('/api/me').then(r=>r.ok?r.json():null).catch(()=>null);if(!me){location.href='/login.html';return}ROLE=me.role;
 if(me.login){$('userB').textContent=`${me.user} · ${me.role==='admin'?L('web.rows_10'):L('web.rows_9')}`;$('userB').classList.remove('hidden');$('um').classList.remove('hidden');$('umAv').textContent=(String(me.user)[0]||'?').toUpperCase();$('logout').classList.remove('hidden')}
 const cat=await fetch('/api/catalog').then(r=>r.ok?r.json():null).catch(()=>null);if(cat)applyCatalog(cat);await loadCrit();
 const h=await fetch('/api/instances/history?secs=300').then(r=>r.ok?r.json():{}).catch(()=>({}));for(const[n,p]of Object.entries(h))OVH[n]=p.map(([t,v])=>({t,v}));
 const tick=async()=>{await loadInsts();const ls=liveInsts();if(ls[0]){EDITION=ls[0].edition;editionBadge();instChips()}
  ls.forEach(x=>{const a=OVH[x.name]=OVH[x.name]||[];if(x.database==='up'&&(!a.length||x.now_ms-a[a.length-1].t>=1500))a.push({t:x.now_ms,v:x.load_pct||0});while(a.length&&a[0].t<x.now_ms-300e3)a.shift()});ovDraw()};
 await tick();setInterval(tick,2000);addEventListener('resize',ovDraw);if(ROLE==='admin'&&new URLSearchParams(location.search).get('manage'))ovManage()}
function ovDraw(){const ls=liveInsts(),el=$('ov');if(!ls.length)return;const PD=OVP&&OVP.data&&OVP.data!=='wait'?OVP.data:null,per=x=>PD&&PD[x.name]&&!PD[x.name].error?PD[x.name]:null;
 const lg=ls.map(x=>`<span class="ovl" style="--ic:${instColor(x)}"><i></i>${esc(dispName(x))}</span>`).join('');
 const card=x=>{if(OVP)return pcard(x,per(x));const k=instKey(x),pct=x.cpu_cores?x.db_time_aas/x.cpu_cores*100:0,gc=x.level>=2?'var(--crit)':x.level===1?'var(--warn)':'var(--ok)';
  const big=x.view?x.view.big:'';
  return `<a class="ovc" href="/?instance=${encodeURIComponent(x.name)}" style="--ic:${instColor(x)};--sc:${SK[k]}"><div class="ovt"><i></i><b>${esc(dispName(x))}</b><span class="sb2">${x.nodata?L('web.ov_nodata_b'):SKL[k]}</span></div>
  <div class="ovs"><div class="sic">${`<svg viewBox="0 0 24 24">${ICO[x.view&&x.view.ic]||ICO[k]||ICO.none}</svg>`}</div><div><div class="ovn">${esc(big)}</div><small class="muted">${esc(x.label||'')}</small>${x.nodata&&x.collect_error?`<small class="muted ovce">${esc(x.collect_error)}</small>`:''}</div></div>
  <div class="mh"><span>${L('web.mx_load')}</span><b>${Math.round(pct)}%</b><small>${(x.db_time_aas||0).toFixed(1)}${L('web.m')} / ${L('web.cpus',{n:x.cpu_cores||'–'})}</small></div><div class="gauge"><i style="width:${Math.min(100,pct/2).toFixed(1)}%;background:${gc}"></i><u></u></div>
  <canvas class="ovsp" data-sp="${esc(x.name)}"></canvas>
  <div class="ovf">${x.open_incident?`<span class="chip crit">${L('web.ov_inc')}</span>`:''}${x.critical?`<span class="chip crit">${L('web.ov_crit',{n:x.critical})}</span>`:''}${x.warn?`<span class="chip warn">${L('web.ov_warn',{n:x.warn})}</span>`:''}${!x.open_incident&&!x.critical&&!x.warn&&!x.nodata?`<span class="chip ok">${L('web.hl_ok')}</span>`:''}</div></a>`};
 const nl=INSTS.filter(x=>x.database==='not_licensed');
 patch(el,`<div class="ovhd"><h2>${L('web.ov_title')} <small class="muted">${ls.length}${L('web.ov_n')}</small></h2><div class="ovlg">${lg}</div>${ROLE==='admin'?`<button class="btn" data-ovman="1">${L('web.ov_manage')}</button>`:''}</div>
 ${typeof ovRange==='function'?ovRange():''}
 <div class="ovch"><div class="mh"><span>${OVP?L('web.ov_pchart'):L('web.ov_chart')}</span>${OVP?`<small>${esc(fmtDate(OVP.from))} ~ ${esc(fmtDate(OVP.to))}${PD?` · ${esc(TIERL[(Object.values(PD).find(v=>v&&v.tier)||{}).tier]||'')}`:''}</small>`:''}</div>${OVP&&!PD?`<p class="muted">${OVP.err?esc(OVP.err):L('web.out_13')}</p>`:''}<canvas id="ovc"></canvas></div>
 ${OVP?(PD?ovMap(ls.map(x=>Object.assign({},x,{database:'up',nodes:(per(x)||{}).nodes||{}})),ls.some(x=>per(x)&&per(x).nodes_partial)):''):ovMap(ls)}${OVP?'':ovRepl(ls)}<div class="ovg">${ls.map(card).join('')}</div>
 ${nl.length?`<p class="muted"><small>${L('web.ov_nl',{v:nl.map(x=>esc(x.name)).join(', ')})}</small></p>`:''}`);
 const cv2=$('ovc');ovChart(cv2,ls,true);document.querySelectorAll('canvas[data-sp]').forEach(c=>{const x=ls.find(y=>y.name===c.dataset.sp);if(x)ovChart(c,[x],false)})}
/* the overview of a stored period (an addon's, pro.js) instead of the live minutes */
let OVP=null,ovF='',ovT='';
const fmtN=v=>Number.isInteger(v)?String(v):v.toFixed(1);
const TIERL={rollup_5s:L('web.ov_t5s'),rollup_1m:L('web.ov_t1m'),rollup_10m:L('web.ov_t10m')};
const PSTATE={idle:'idle',ok:'ok',busy:'busy',bottleneck:'bad',no_data:'idle'};
const dtl=ms=>{const d=new Date(ms);return new Date(ms-d.getTimezoneOffset()*60e3).toISOString().slice(0,16)};
/* the engine map for every server at once: each node shows each server's sessions in its colour */
function ovMap(ls,partial){const up=ls.filter(x=>x.database==='up'),cnt=(x,id)=>(x.nodes||{})[id]||0;let mx=1;N.forEach(n=>up.forEach(x=>mx=Math.max(mx,cnt(x,n.id))));
 const known=new Set(N.map(n=>n.id)),other=up.reduce((t,x)=>t+Object.entries(x.nodes||{}).filter(([k])=>!known.has(k)).reduce((a,[,v])=>a+v,0),0);
 const node=n=>{const vs=up.map(x=>[x,cnt(x,n.id)]).filter(([,v])=>v>0),tot=vs.reduce((t,[,v])=>t+v,0),top=vs.slice().sort((a,b)=>b[1]-a[1])[0];
  return `<div class="ovnd${tot?' on':''}" style="${top?`--ic:${instColor(top[0])}`:''}" title="${esc(n.n)}"><div class="ovnh"><span>${esc(n.s||n.n)}</span><b>${tot?fmtN(tot):''}</b></div>
  <div class="ovnb">${vs.map(([x,v])=>`<i style="flex:${v};background:${instColor(x)}" title="${esc(dispName(x))} ${v}"></i>`).join('')}</div>
  ${vs.length?`<div class="ovnc">${vs.map(([x,v])=>`<span style="--ic:${instColor(x)}"><i></i>${fmtN(v)}</span>`).join('')}</div>`:''}</div>`};
 const cols=R.map(r=>{const ns=N.filter(n=>n.r===r.id&&n.src!=='rate'&&n.src!=='user').sort((a,b)=>a.row-b.row);if(!ns.length)return'';return `<div class="ovcol"><h4>${esc(r.n)}</h4>${ns.map(node).join('')}</div>`}).join('');
 return `<div class="ovch"><div class="mh"><span>${L('web.ov_map')}</span>${other?`<small>${L('web.ov_other',{n:fmtN(other)})}</small>`:''}${OVP?`<small>${L('web.ov_pmap')}${partial?' · '+L('web.ov_partial'):''}</small>`:''}</div><div class="ovmap">${cols}</div></div>`}
/* server management (admin, overview): every server's connection, display name and colour. Names and
   colours apply at once; connections (add, remove, change) are saved together and apply after a restart. */
let MLAB=null;
function ovManage(){let d=$('ovDlg');if(!d){d=document.createElement('div');d.id='ovDlg';d.className='dlgb';document.body.appendChild(d)}
 d.classList.remove('hidden');MLAB=null;if(!SRV||!EDI)loadSrv();ovManRender()}
function ovManRender(){const d=$('ovDlg');if(!d||d.classList.contains('hidden'))return;
 let body;if(!SRV||!EDI)body=`<p class="muted">${SRVERR?esc(SRVERR):L('web.out_9')}</p>`;
 else{if(!MLAB)MLAB=EDI.map(x=>(SRV.labels||{})[x.name]||'');
  const src={ui:L('web.many'),env:L('web.many_2'),demo:L('web.many_3')}[SRV.instances_source]||'';
  body=`${restartBar()}<p class="muted"><small>${L('web.ov_man_note')} ${esc(src)}</small></p>
  ${EDI.map((x,i)=>{const live=INSTS.find(y=>y.name===x.name&&x.name),k=live?instKey(live):null;
   return `<div class="msrv" style="--ic:${live?instColor(live):'var(--line)'}"><div class="mrow"><input type="color" data-icolor="${esc(x.name)}" value="${live?instColor(live):'#888888'}"${live&&live.database!=='not_licensed'?'':' disabled'} title="${L('web.ov_color')}">
    <label class="fld"><span>${L('web.ov_label')}</span><input data-mlab="${i}" maxlength="40" value="${esc(MLAB[i]||'')}" placeholder="${esc(x.name||'')}"></label>
    <span class="mst">${!live?`<span class="chip">${L('web.ov_new')}</span>`:live.database==='not_licensed'?`<span class="chip warn">${L('web.ov_unlic')}</span>`:`<span class="sb2" style="--sc:${SK[k]}">${SKL[k]}</span>`}</span></div>${connCard(i,true)}</div>`}).join('')}
  <p class="muted"><small>${SRV.licensed_instances==null?L('web.cards_10_pro'):L('web.cards_10',{licensed_instances:SRV.licensed_instances})}</small></p>`}
 d.innerHTML=`<div class="dlg wide" role="dialog" aria-modal="true"><h2>${L('web.ov_manage')}</h2>${body}
 <div class="acts sticky">${SRV&&EDI?`<button class="btn" data-addi="1">${L('web.ov_add')}</button><button class="btn pri" data-mman="save">${L('web.ov_save')}</button>`:''}<button class="btn" data-mman="close">${L('web.ov_close')}</button></div></div>`}
const paneAndDlg=()=>{pane();ovManRender()};
document.addEventListener('input',e=>{const t=e.target;if(t.dataset.mlab!=null&&MLAB)MLAB[+t.dataset.mlab]=t.value});
document.addEventListener('click',async e=>{if(e.target.closest('[data-ovman]')){ovManage();return}
 const b=e.target.closest('[data-mman]');if(!b){if(e.target.id==='ovDlg')$('ovDlg').classList.add('hidden');return}const d=$('ovDlg');
 if(b.dataset.mman==='close'){d.classList.add('hidden');return}
 const labels={};EDI.forEach((x,i)=>{if(x.name)labels[x.name]=(MLAB[i]||'').trim()});
 // display names first (by the names being saved), then the connections
 // connections only when they changed, so renaming alone never asks for a restart
 const cur=instBody(),was=SRV.instances.map(x=>({name:x.name||'',host:x.host||'',port:+x.port||0,dbname:x.dbname||'',user:x.user||'',password:'',sslmode:x.sslmode||'prefer',sslrootcert:x.sslrootcert||''}));
 const body={labels};if(JSON.stringify(cur)!==JSON.stringify(was))body.instances=cur;
 const j=await api('PUT','/api/settings/server',body);if(j){note(j.message+(j.notes&&j.notes.length?' '+j.notes.join(' · '):''),'info');SVE={};EDI=null;MLAB=null;loadSrv();await loadInsts();ovDraw()}});
document.addEventListener('keydown',e=>{if(e.key==='Escape'&&$('ovDlg'))$('ovDlg').classList.add('hidden')});
function ovChart(cv2,ls,axes){const r=cv2.getBoundingClientRect(),W=Math.max(10,r.width),H=Math.max(10,r.height);cv2.width=W*dpr;cv2.height=H*dpr;const c=cv2.getContext('2d');c.setTransform(dpr,0,0,dpr,0,0);c.clearRect(0,0,W,H);
 const PD=OVP&&OVP.data&&OVP.data!=='wait'?OVP.data:null;if(OVP&&!PD)return;
 const ser=x=>PD?((PD[x.name]&&PD[x.name].points)||[]).map(([t,v])=>({t,v})):(OVH[x.name]||[]);
 const now2=PD?OVP.to:Math.max(...ls.map(x=>x.now_ms||0)),span=PD?OVP.to-OVP.from:300e3,t0=now2-span,pl=axes?40:0,pb=axes?18:2,pt=4;let mx=100;ls.forEach(x=>ser(x).forEach(p=>mx=Math.max(mx,p.v*1.1)));
 const X=t=>pl+(t-t0)/span*(W-pl-4),Y=v=>H-pb-v/mx*(H-pb-pt);
 c.font='11px Geist,"Noto Sans KR",system-ui';c.fillStyle=C.mute;c.strokeStyle=al(C.mute,.25);c.lineWidth=1;
 if(axes){const st=mx>300?100:50;for(let v=0;v<=mx;v+=st){const y=Math.round(Y(v))+.5;c.beginPath();c.moveTo(pl,y);c.lineTo(W-4,y);c.stroke();c.textAlign='right';c.textBaseline='middle';c.fillText(v+'%',pl-6,y)}
  c.textAlign='center';c.textBaseline='bottom';if(PD){for(let k=0;k<=5;k++){const t=t0+span*k/5,d=new Date(t);c.fillText(span>36*3600e3?fmtDate(t):`${p2(d.getHours())}:${p2(d.getMinutes())}`,Math.max(pl+20,Math.min(W-30,X(t))),H)}}
  else for(let m=5;m>=0;m--){const t=now2-m*60e3;c.fillText(m?`-${m}${L('web.ov_min')}`:L('web.ov_now'),Math.min(W-16,X(t)),H)}
  c.setLineDash([4,4]);c.strokeStyle=al(C.crit,.6);const y1=Math.round(Y(100))+.5;c.beginPath();c.moveTo(pl,y1);c.lineTo(W-4,y1);c.stroke();c.setLineDash([])}
 else{c.fillStyle=al(C.mute,.3);c.fillRect(0,H-pb,W,1)}
 ls.forEach(x=>{const a=ser(x).filter(p=>p.t>=t0);if(!a.length)return;const col=instColor(x);c.beginPath();a.forEach((p,i)=>i?c.lineTo(X(p.t),Y(p.v)):c.moveTo(X(p.t),Y(p.v)));c.strokeStyle=col;c.lineWidth=axes?2:1.5;c.stroke();
  if(!axes){c.lineTo(X(a[a.length-1].t),H-pb);c.lineTo(X(a[0].t),H-pb);c.closePath();c.fillStyle=col+'33';c.fill()}})}
document.addEventListener('change',async e=>{const t=e.target.closest('input[data-icolor]');if(!t)return;const j=await api('PUT','/api/settings/server',{colors:{[t.dataset.icolor]:t.value}});if(j){if(SRV){SRV.colors=Object.assign({},SRV.colors,{[t.dataset.icolor]:t.value})}loadInsts()}});
function paneCov(){const NV=N.filter(n=>!n.hide),cnt={};NV.forEach(n=>cnt[n.cov]=(cnt[n.cov]||0)+1);
 return `<h3 id="covSec">${L('web.cnt_4')} <small>${NV.length}${L('web.cnt_5')}</small></h3><p class="muted">${L('web.cnt_6')}</p>
 <div class="acts"><button class="btn${showCov?' pri':''}" data-cov="1">${showCov?L('web.cnt'):L('web.cnt_2')}</button></div><h3>${L('web.cnt_7')}</h3>
 <div class="cov">${Object.entries(COV).map(([k,[n,col,d]])=>`<div class="cv"><i style="background:${col}"></i><b>${n}</b><small class="muted">${cnt[k]||0}${L('web.fmtRate')}</small><span>${d}: ${NV.filter(x=>x.cov===k).map(x=>x.s).join(', ')||L('web.g_8')}</span></div>`).join('')}</div>${CAT&&CAT.notes.length?`<h3>${L('web.cnt_3')}</h3>${CAT.notes.map(t=>`<p class="muted">· ${esc(t)}</p>`).join('')}`:''}`}
const fmtDate=ms=>{const d=new Date(ms);return `${d.getMonth()+1}/${d.getDate()} ${p2(d.getHours())}:${p2(d.getMinutes())}`};
let archAt=null,archLen='5';
let RGP=null,RGI=null,RGK=null,rgF='',rgT='';
/* ---------- screens: the dashboard (map + live panel) or one full page ---------- */
let SCREEN='dash';
const PAGES={h:()=>paneHealth(),d:()=>paneDbs(),n:()=>pageNodes(),p:()=>paneRange(),g:()=>paneSettings()};
// The period page and the licence and storage settings come with an addon (pro.js).
const ADDON=()=>typeof paneLic==='function';
function go(k,opts){
 if(k==='sv'){if(SCREEN!=='dash'){SCREEN='dash';scrUi();layout()}const u=new URL(location.href);u.searchParams.delete('go');history.replaceState(null,'',u);svOpen(opts||{});navUi();return}
 if(typeof SV!=='undefined'&&SV.open)svClose();
 SCREEN=PAGES[k]&&(k!=='p'||ADDON())?k:'dash';scrUi();
 if(SCREEN==='g'){if(LIVE){SET=null;wsSend({type:'get_settings'})}loadSrv();if(GS==='a')loadUsers()}
 if(SCREEN==='d')loadDbs(true);
 const u=new URL(location.href);if(SCREEN==='dash')u.searchParams.delete('go');else u.searchParams.set('go',SCREEN);history.replaceState(null,'',u);
 $('page').__h=null;pane();$('page').scrollTop=0;if(SCREEN==='dash'){layout();slow()}}
const toDash=()=>{if(SCREEN!=='dash')go('dash')};
function scrUi(){document.body.classList.toggle('pg',SCREEN!=='dash');navUi()}
function navUi(){const cur=typeof SV!=='undefined'&&SV.open?'sv':SCREEN;document.querySelectorAll('.nv[data-go]').forEach(b=>b.classList.toggle('on',b.dataset.go===cur))}
document.addEventListener('click',e=>{const b=e.target.closest('[data-go]');if(!b)return;e.preventDefault();if(VIEW_ALL){location.href=b.dataset.go==='dash'?'/':'/?go='+b.dataset.go;return}go(b.dataset.go)});
/* the node page: every node by region on the left, the chosen one on the right */
function pageNodes(){const NV=N.filter(n=>!n.hide);
 const grp=R.map(r=>{const ns=NV.filter(n=>n.r===r.id).sort((a,b)=>a.row-b.row);if(!ns.length)return'';
  return `<div class="ngrp"><h4>${esc(r.n)}</h4>${ns.map(n=>`<button class="nli${selNode===n.id?' on':''}" data-node="${esc(n.id)}">${nodeDot(n)}<span>${esc(n.n)}</span>${n.auto?'<small class="chip">auto</small>':''}</button>`).join('')}</div>`}).join('');
 return `<h2>${L('page.nav_n')}</h2><p class="muted">${L('web.pg_nodes_sub')}</p><div class="pg2"><aside class="pgl">${grp}</aside><section class="pgr">${paneNode()}</section></div>`}
function pane(){const fa=document.activeElement,box=SCREEN==='dash'?$('pane'):$('page');if(fa&&/^(INPUT|SELECT|TEXTAREA)$/.test(fa.tagName)&&box.contains(fa))return;navUi();
 if(SCREEN!=='dash'){patch($('page'),`<div class="pgin pg-${SCREEN}">${PAGES[SCREEN]()}</div>`);if(SCREEN==='p')rgDraw();return}
 tab='s';patch($('pane'),paneSessions())}
/* header pop-overs: the time picker and the user menu */
function tpHtml(){const it=(k,l,d,dis)=>`<button class="pi" data-tp="${k}"${dis?' disabled':''}><span>${l}</span>${d?`<small>${d}</small>`:''}</button>`;
 return `${it('live',L('web.tp_live'),L('web.tp_live_d'))}${typeof tpStored==='function'?tpStored(it):''}
 <div class="psep"></div>${it('sv',L('web.tp_sv'))}`}
const popShut=()=>document.querySelectorAll('.pop.open').forEach(p=>p.classList.remove('open'));
document.addEventListener('click',e=>{const pb=e.target.closest('.popb'),inside=e.target.closest('.popd');
 document.querySelectorAll('.pop.open').forEach(p=>{if(!(pb&&pb.parentElement===p)&&!(inside&&p.contains(inside)))p.classList.remove('open')});
 if(pb){const p=pb.parentElement;if(p.id==='tp')$('tpD').innerHTML=tpHtml();p.classList.toggle('open');return}
 const t=e.target.closest('[data-tp]');if(!t)return;popShut();const k=t.dataset.tp;
 if(k==='live'){go('dash');$('live').click()}else if(k==='sv')go('sv');
 else if(k[0]==='r'){const h=+k.slice(1),end=Date.now()-(skew||0);RGK=String(h);go('p');startRange(end-h*3600e3,end)}
 else{go('p');setTimeout(()=>{const i=$(k==='custom'?'rgF':'archAt');if(i){i.scrollIntoView({block:'center'});i.focus()}},60)}});
document.addEventListener('keydown',e=>{if(e.key==='Escape')popShut()});

/* ---------- collection settings ---------- */
let SET=null,ROLE='viewer',LOGIN=false;
const SLAB={'xray.session_sample_interval_ms':L('web.SLAB'),'xray.proc_cpu_interval_ms':L('web.SLAB_2'),'xray.sample_interval_ms':L('web.SLAB_3'),'xray.stats_interval_ms':L('web.SLAB_4'),'xray.slow_stats_interval_ms':L('web.SLAB_5'),'xray.cpu_budget_percent':L('web.SLAB_6'),'xray.track_planning':L('web.SLAB_7'),'xray.track_execution':L('web.SLAB_8'),'xray.database':L('web.SLAB_9'),'xray.plan_capture':L('web.SLAB_pc'),'xray.plan_slow_ms':L('web.SLAB_ps'),'xray.plan_mask_literals':L('web.SLAB_pm')};
const SDESC={'xray.session_sample_interval_ms':L('web.SDESC'),
 'xray.proc_cpu_interval_ms':L('web.SDESC_2'),
 'xray.sample_interval_ms':L('web.SDESC_3'),
 'xray.stats_interval_ms':L('web.SDESC_4'),
 'xray.slow_stats_interval_ms':L('web.SDESC_5'),
 'xray.cpu_budget_percent':L('web.SDESC_6'),
 'xray.track_planning':L('web.SDESC_7'),
 'xray.track_execution':L('web.SDESC_8'),
 'xray.database':L('web.SDESC_9'),
 'xray.plan_capture':L('web.SDESC_pc'),
 'xray.plan_slow_ms':L('web.SDESC_ps'),
 'xray.plan_mask_literals':L('web.SDESC_pm')};
// Detail presets: [label, what it means, values]. The first is the defaults.
const PRESETS=[
 [L('web.PRESETS'),L('web.PRESETS_2'),{'xray.session_sample_interval_ms':200,'xray.proc_cpu_interval_ms':5000,'xray.sample_interval_ms':1000,'xray.stats_interval_ms':10000,'xray.slow_stats_interval_ms':60000,'xray.cpu_budget_percent':2}],
 [L('web.PRESETS_3'),L('web.PRESETS_4'),{'xray.session_sample_interval_ms':50,'xray.proc_cpu_interval_ms':1000,'xray.sample_interval_ms':250,'xray.stats_interval_ms':2000,'xray.slow_stats_interval_ms':10000,'xray.cpu_budget_percent':5}],
 [L('web.PRESETS_5'),L('web.PRESETS_6'),{'xray.session_sample_interval_ms':20,'xray.proc_cpu_interval_ms':500,'xray.sample_interval_ms':100,'xray.stats_interval_ms':1000,'xray.slow_stats_interval_ms':5000,'xray.cpu_budget_percent':10}],
 [L('web.PRESETS_7'),L('web.PRESETS_8'),{'xray.session_sample_interval_ms':10,'xray.proc_cpu_interval_ms':100,'xray.sample_interval_ms':50,'xray.stats_interval_ms':500,'xray.slow_stats_interval_ms':1000,'xray.cpu_budget_percent':25}]];
let PRESQL=null;// the preset whose SQL is shown (when the monitor cannot apply settings itself)
document.addEventListener('click',e=>{const b=e.target.closest('[data-precopy]');if(!b)return;const t=presetSql(PRESETS[+b.dataset.precopy][2]);navigator.clipboard.writeText(t).then(()=>note(L('web.pre_copied'),'info'),()=>note(L('web.an_fail'),'error'))});
const presetSql=v=>Object.entries(v).map(([k,x])=>`ALTER SYSTEM SET ${k} = '${x}';`).join('\n')+'\nSELECT pg_reload_conf();';
function paneCollect(){
 if(!LIVE)return `<p class="muted">${L('web.paneCollect_2')}</p>${srvFields('interval',L('web.paneCollect'))}`;
 if(!SET)return `<p class="muted">${L('web.out_9')}</p>`;
 const cur=Object.fromEntries(SET.pg.map(x=>[x.name,x.value]));
 const match=PRESETS.findIndex(([,,v])=>Object.entries(v).every(([k,x])=>cur[k]!=null&&+cur[k]===x));
 const pre=PRESETS.map(([n,d,v],i)=>`<button class="it${i===match?' on':''}" data-preset="${i}"><span class="p">${n}</span><span class="m"><span>${esc(d)}</span><span>${L('web.pre_3',{v:v['xray.session_sample_interval_ms'],v2:v['xray.proc_cpu_interval_ms']/1000,v3:v['xray.sample_interval_ms'],v4:v['xray.cpu_budget_percent']})}</span></span><span class="t">${i===match?L('web.pre'):SET.can_apply?L('web.pre_2'):'SQL'}</span></button>${!SET.can_apply&&PRESQL===i?`<div class="presql"><div class="presqlh"><small class="muted">${L('web.b')}</small><button class="btn" data-precopy="${i}">${L('web.pre_copy')}</button></div><div class="sql">${esc(presetSql(v))}</div></div>`:''}`).join('');
 const ORD=Object.keys(SLAB);const ms=x=>x.unit==='ms',sec=v=>String(+(+v/1000).toFixed(3));const row1=x=>{const num=/^-?[0-9.]+$/.test(x.value),ed=SET.can_apply&&x.context==='sighup'&&x.can!==false;const u=x.unit?` ${x.unit}`:'';
  const S_=ms(x),uu=S_?L('web.S_'):u,show=v=>S_?sec(v):v;
  const rng=x.min!=null?`${show(x.min)}–${show(x.max)}${uu}`:x.value==='on'||x.value==='off'?'on / off':'';
  const inp=ed?(num?`<input data-set="${esc(x.name)}" data-ms="${S_?1:''}" value="${esc(show(x.value))}" inputmode="decimal" aria-label="${esc(SLAB[x.name]||x.name)}">`:`<select data-set="${esc(x.name)}"><option${x.value==='on'?' selected':''}>on</option><option${x.value==='off'?' selected':''}>off</option></select>`):`<b>${esc(show(x.value))}${uu}</b>`;
  return `<div class="setr"><div><b>${esc(SLAB[x.name]||x.name)}</b><br><small class="muted">${esc(x.name)}</small></div><div class="setv">${inp}${ed&&num?`<small>${esc(uu)}</small>`:''}</div><p class="setd">${esc(SDESC[x.name]||x.desc)}<br><span>${L('web.inp_3',{v:esc(rng)})} ${esc(show(x.default))}${esc(uu)}${x.context==='postmaster'?L('web.inp'):''}${x.pending_restart?L('web.inp_2'):''}</span></p></div>`};
 const srt=[...SET.pg].sort((a,b)=>(ORD.indexOf(a.name)+1||99)-(ORD.indexOf(b.name)+1||99)),isPl=x=>x.name.startsWith('xray.plan_');
 const rows=srt.filter(x=>!isPl(x)).map(row1).join(''),prow=srt.filter(isPl).map(row1).join('');
 const lq=(CR().long_query||{warn:5}).warn;
 const plans=prow&&ADDON()?`<h3>${L('web.pl_set')}</h3><div class="rows">${prow}<div class="setr"><div><b>${L('web.pl_long')}</b><br><small class="muted">long_query</small></div><div class="setv"><b>${lq} ${L('web.cr_u_s')}</b></div><p class="setd">${L('web.pl_long_d')}<br><button class="btn" data-gs="j" data-crfocus="long_query">${L('web.pl_long_go')}</button></p></div></div>`:'';

 return `
 <h3>${L('web.inp_6')}</h3><div>${pre}</div>
 ${SET.reason?`<p class="why">${esc(SET.reason)}</p>`:''}
 <h3>${L('web.inp_7')}</h3><div class="rows">${rows||`<p class="muted">${L('web.g_8')}</p>`}</div>
 ${plans}
 ${SET.can_apply?`<div class="acts"><button class="btn" data-apply="1">${L('web.inp_4')}</button><button class="btn" data-getset="1">${L('web.inp_5')}</button></div>`:''}
 <p class="muted"><small>${L('web.inp_8')}</small></p>
 ${srvFields('interval',L('web.paneCollect'))}`}

/* ---------- settings: sub-pages ----------
   Collection: the extension's xray.* (applied at once with ALTER SYSTEM) and the server's intervals.
   Connection / Server / Storage / License: saved by the server in settings.json, applied on restart.
   Accounts: accounts (admin) and one's own password. */
let GS='c',SRV=null,SRVERR='',EDI=null,SVE={},USERS=null,TESTR={},LICT='';
const GSL=[['c',L('web.GSL')],['j',L('web.cr_tab')],['n',L('web.GSL_2')],['v',L('web.GSL_3')],['s',L('web.GSL_4')],['l',L('web.GSL_5')],['x',L('web.sec_tab')],['a',L('web.GSL_6')],['m',L('web.GSL_7')]];
function loadSrv(){if(ROLE!=='admin'){SRV=null;return}fetch('/api/settings/server').then(r=>r.ok?r.json():r.json().then(j=>Promise.reject(j.error||r.status))).then(j=>{SRV=j;SRVERR='';if(!EDI)EDI=j.instances.map(i=>Object.assign({password:''},i));paneAndDlg()}).catch(e=>{SRVERR=String(e);paneAndDlg()})}
function loadUsers(){if(ROLE!=='admin'){USERS=null;return}fetch('/api/users').then(r=>r.ok?r.json():null).then(j=>{USERS=j;pane()})}
const fval=f=>SVE[f.key]!=null?SVE[f.key]:f.saved!=null?f.saved:f.running!=null?f.running:'';
function srvFields(group,title){if(ROLE!=='admin')return '';if(!SRV)return `<h3>${esc(title)}</h3><p class="muted">${SRVERR?esc(SRVERR):L('web.out_9')}</p>`;
 const rows=SRV.fields.filter(f=>f.group===group).map(f=>{const v=fval(f),run=f.running!=null?f.running:f.default,num=f.min!=null;
  const diff=String(v||f.default)!==String(run)?` ${L('web.diff_2')} ${esc(run||L('web.diff'))}`:'';
  return `<div class="setr wide"><div><b>${esc(f.label)}</b><br><small class="muted">${esc(f.key)}</small></div><div class="setv"><input data-sv="${esc(f.key)}" value="${esc(v)}" placeholder="${esc(f.default||L('web.diff'))}"${num?' inputmode="numeric"':''} aria-label="${esc(f.label)}">${f.unit?`<small>${esc(f.unit)}</small>`:''}</div><p class="setd">${esc(f.desc)}<br><span>${num?`${L('web.diff_3',{min:f.min,max:f.max,v:esc(f.unit)})} `:''}${L('web.PRESETS_3')} ${esc(f.default||L('web.diff'))}${f.saved!=null?L('web.diff_4'):''}${diff}</span></p></div>`}).join('');
 return `<h3>${esc(title)}</h3><div class="rows">${rows}</div><div class="acts">${L('web.diff_5',{group})}</button></div>`}
function restartBar(){return SRV&&SRV.pending_restart?`<div class="why rbar">${L('web.restartBar')} <button class="btn" data-restart="1">${L('web.restartBar_2')}</button></div>`:''}
/* one connection form (EDI[i]); rm: offer removing it */
function connCard(i,rm){const x=EDI[i],many=EDI.length>1;
 const sel=`<select data-inst="${i}" data-f="sslmode">${SRV.sslmodes.map(m=>`<option${m===x.sslmode?' selected':''}>${m}</option>`).join('')}</select>`;
 const inp=(f,v,ph,t)=>`<label class="fld"><span>${ph}</span><input data-inst="${i}" data-f="${f}" value="${esc(v)}"${t?` type="${t}"`:''}${f==='password'?` placeholder="${x.has_password?L('web.inp_9'):L('web.inp_10')}" autocomplete="new-password"`:''}></label>`;
 return `<div class="card">${many||x.name?inp('name',x.name,L('web.cards')):''}<div class="grid2">${inp('host',x.host,L('web.h_2'))}${inp('port',x.port,L('web.cards_2'))}${inp('dbname',x.dbname,'DB')}${inp('user',x.user,L('web.cards_3'))}${inp('password',x.password,L('web.inp_10'),'password')}<label class="fld"><span>sslmode</span>${sel}</label></div>${inp('sslrootcert',x.sslrootcert,L('web.cards_4'))}
  <div class="acts">${L('web.cards_6',{i})}</button>${rm&&many?`${L('web.cards_5',{i})}</button>`:''}</div>${TESTR[i]?`<ul class="chk">${TESTR[i].map(l=>`<li class="${l.ok?'ok':'bad'}">${esc(l.text)}</li>`).join('')}</ul>`:''}</div>`}
/* with several servers: each server's settings show its own connection only; all of them are managed
   in the overview (All › Manage servers). The save still sends every connection, the others unchanged. */
const ownConnOnly=()=>PRO()&&!VIEW_ALL&&EDI&&EDI.length>1;
function paneConn(){if(ROLE!=='admin')return `<p class="muted">${L('web.paneConn')}</p>`;if(!SRV||!EDI)return `<p class="muted">${SRVERR?esc(SRVERR):L('web.out_9')}</p>`;
 const src={ui:L('web.many'),env:L('web.many_2'),demo:L('web.many_3')}[SRV.instances_source]||'';
 if(ownConnOnly()){const me=curInst()||EDI[0].name;let i=EDI.findIndex(x=>x.name===me);if(i<0)i=0;
  return `<p class="muted"><small>${esc(src)} ${L('web.cards_7')}</small></p>${connCard(i,false)}
  <div class="acts"><button class="btn" data-savei="1">${L('web.cards_9')}</button><a class="btn" href="/?view=all&manage=1">${L('web.ov_goman')}</a></div>
  <p class="muted"><small>${L('web.ov_own')}</small></p>`}
 return `<p class="muted"><small>${esc(src)} ${L('web.cards_7')}</small></p>${EDI.map((x,i)=>connCard(i,true)).join('')}
 <div class="acts"><button class="btn" data-addi="1">${L('web.cards_8')}</button><button class="btn" data-savei="1">${L('web.cards_9')}</button></div>
 <p class="muted"><small>${SRV.licensed_instances==null?L('web.cards_10_pro'):L('web.cards_10',{licensed_instances:SRV.licensed_instances})}</small></p>`}
function paneAcc(){const me=`<h3>${L('web.me')}</h3><div class="grid2"><label class="fld"><span>${L('web.me_2')}</span><input id="pwC" type="password" autocomplete="current-password"></label><label class="fld"><span>${L('web.me_3')}</span><input id="pwN" type="password" autocomplete="new-password"></label></div><div class="acts"><button class="btn" data-pw="1">${L('web.me_4')}</button></div>`;
 if(!LOGIN)return `<p class="muted">${L('web.me_5')}</p>`;
 if(ROLE!=='admin')return me;if(!USERS)return `<p class="muted">${L('web.out_9')}</p>`+me;
 const rows=USERS.users.map(u=>`<div class="setr"><div><b>${esc(u.name)}</b>${u.name===USERS.me?` <small class="muted">${L('web.rows')}</small>`:''}</div><div class="setv">${L('web.rows_3',{v:esc(u.name),v2:u.role==='admin'?' selected':''})}</option>${L('web.rows_4',{v:u.role==='viewer'?' selected':''})}</option></select>${u.name===USERS.me?'':` ${L('web.rows_2',{v:esc(u.name)})}</button>`}</div></div>`).join('');
 return `<h3>${L('web.GSL_6')}</h3><p class="muted"><small>${L('web.rows_5')}</small></p><div class="rows">${rows}</div>
 <h3>${L('web.rows_6')}</h3><div class="grid2"><label class="fld"><span>${L('web.rows_7')}</span><input id="nuN" autocomplete="off"></label><label class="fld"><span>${L('web.rows_8')}</span><select id="nuR"><option value="viewer">${L('web.rows_9')}</option><option value="admin">${L('web.rows_10')}</option></select></label><label class="fld"><span>${L('web.rows_11')}</span><input id="nuP" type="password" autocomplete="new-password"></label></div><div class="acts"><button class="btn" data-uadd="1">${L('web.rows_12')}</button></div>${me}`}
function paneSettings(){if((GS==='s'&&!PRO())||(GS==='l'&&!ADDON()))GS='c';const sub=`<div class="seg">${GSL.filter(([k])=>(k!=='s'||PRO())&&(k!=='l'||ADDON())).map(([k,l])=>`<button class="btn${GS===k?' on':''}" data-gs="${k}">${l}</button>`).join('')}</div>`;
 if(GS==='r')GS='c';const body=GS==='c'?paneCollect()+paneCov():GS==='n'?paneConn():GS==='v'?(ROLE==='admin'?srvFields('server',L('web.body')):`<p class="muted">${L('web.body_2')}</p>`):GS==='s'?(ROLE!=='admin'?`<p class="muted">${L('web.body_2')}</p>`:`${PRO()&&typeof stoHtml==='function'?stoHtml():''}${srvFields('pro',L('web.body_4'))}<p class="muted"><small>${L('web.body_5',{v:esc(SRV?SRV.data_dir:'')})}</small></p>`):GS==='l'?paneLic():GS==='m'?paneGraph():GS==='x'?paneSec():GS==='j'?paneCrit():paneAcc();
 return `<h2>${L('web.body_6')}</h2>${sub}${restartBar()}${body}`}
const GPF=[['space',L('web.gp_space'),L('web.gp_space_d'),.4,3,.1],['link',L('web.gp_link'),L('web.gp_link_d'),50,300,10],['area',L('web.gp_area'),L('web.gp_area_d'),0,4,.1],['flow',L('web.gp_flow'),L('web.gp_flow_d'),0,4,.1]];
// Settings › Security: SQL values, addresses, idle logout, trusted proxies. Changes apply at once
// (the page reloads so every screen follows them).
let SEC=null;
function paneSec(){const adm=ROLE==='admin',dis=adm?'':' disabled';if(SEC===null){SEC=0;fetch('/api/settings/security').then(r=>r.ok?r.json():null).then(j=>{SEC=j||{};pane()}).catch(()=>{SEC={};pane()})}
 const pick=(key,cur,opts)=>`<div class="thp">${opts.map(([v,k])=>`<button class="thc lngc${cur===v?' on':''}" data-secpick="${key}" data-v="${v?1:0}"${dis}><b>${L(k)}</b></button>`).join('')}</div>`;
 const px=SEC&&SEC.trusted_proxies?SEC.trusted_proxies.join('\n'):'';
 return `${adm?'':`<p class="why">${L('web.sec_ro')}</p>`}<h3>${L('web.sec_sql')}</h3><p class="muted">${L('web.sec_sql_note')}</p>${pick('show_sql',!!window.SHOW_SQL,[[false,'web.sec_sql_mask'],[true,'web.sec_sql_show']])}`
 +`<h3>${L('web.adr_title')}</h3><p class="muted">${L('web.adr_note')}</p>${pick('show_addr',!!window.SHOW_ADDR,[[false,'web.adr_hide'],[true,'web.adr_show']])}`
 +`<h3>${L('web.sec_idle')}</h3><p class="muted">${L('web.sec_idle_note')}</p><div class="grid2"><label class="fld"><span>${L('web.sec_idle_min')}</span><input id="secIdle" type="number" min="0" max="720" step="1" value="${+window.IDLE_MIN||0}"${dis}></label></div>${adm?`<div class="acts"><button class="btn" data-secsave="idle">${L('web.sec_save')}</button></div>`:''}`
 +`<h3>${L('web.sec_proxy')}</h3><p class="muted">${L('web.sec_proxy_note')}</p>${SEC&&SEC.env_proxies&&!px?`<p class="muted"><small>${L('web.sec_proxy_env',{v:esc(SEC.env_proxies)})}</small></p>`:''}${adm?`<label class="fld"><span>${L('web.sec_proxy_list')}</span><textarea id="secProx" rows="3" placeholder="10.0.0.5&#10;192.168.10.0/24" spellcheck="false">${esc(px)}</textarea></label><div class="acts"><button class="btn" data-secsave="prox">${L('web.sec_save')}</button></div>`:''}`}
function secPut(body){fetch('/api/settings/security',{method:'PUT',headers:{'content-type':'application/json'},body:JSON.stringify(body)}).then(r=>r.json().catch(()=>({}))).then(j=>{if(j&&j.ok)location.reload();else note(j&&j.error||'security')})}
function paneGraph(){const cur=curTheme(),LS=window.LANGS||[],adm=ROLE==='admin';return `<h3>${L('web.lng_title')}</h3><p class="muted">${L(adm?'web.lng_note':'web.lng_note_ro')}</p><div class="thp">${LS.map(l=>`<button class="thc lngc${l.code===window.LANG_CUR?' on':''}" data-langpick="${esc(l.code)}"${adm?'':' disabled'}><b>${esc(l.name)}</b><small class="muted">${esc(l.code)}</small></button>`).join('')}</div><h3>${L('web.th_title')}</h3><p class="muted">${L('web.th_note')}</p><div class="thp">${THEMES.map(k=>`<button class="thc${cur===k?' on':''}" data-themepick="${k}"><span class="thsw th-${k}"><i></i><i></i><i></i></span><span>${L(`page.${k}`).replace(/^[^:]*:\s*/,'')}</span></button>`).join('')}</div><h3>${L('web.lay_title')}</h3><p class="muted">${L('web.lay_note')}</p><div class="acts"><button class="btn" data-layreset="1">${L('web.lay_reset')}</button></div><h3>${L('web.lay_graph')}</h3><p class="muted">${L('web.gp_note')}</p>${GM?'':`<p class="why">${L('web.gp_off')}</p>`}${GPF.map(([k,l,d,lo,hi,st])=>`<label class="gpr"><span>${l}<small>${d}</small></span><input type="range" data-gp="${k}" min="${lo}" max="${hi}" step="${st}" value="${GP[k]}"><output id="gpo-${k}">${GP[k]}</output></label>`).join('')}<div class="acts"><button class="btn" data-gpreset="1">${L('web.gp_reset')}</button></div>`}
document.addEventListener('input',e=>{const t=e.target;if(t.dataset&&t.dataset.gp){setGP(t.dataset.gp,+t.value);const o=$('gpo-'+t.dataset.gp);if(o)o.textContent=t.value}});
document.addEventListener('click',e=>{if(e.target.closest('[data-gpreset]')){GP=Object.assign({},GP0);setGP('link',GP0.link);pane();
 // patch() keeps the existing inputs, and a moved slider ignores its value attribute: set the live values too
 document.querySelectorAll('input[data-gp]').forEach(i=>{const k=i.dataset.gp;i.value=GP[k];const o=$('gpo-'+k);if(o)o.textContent=GP[k]})}});
/* Criteria: what the server judges by. effective = (server value | global value | default) × (server scale | global scale);
   fixed indicators ignore the scale. The server sends the effective values; the editor recomputes them while typing. */
let CRIT=null,CRE=null,CRS='';
const CRDEF={cpu_pct:{warn:100,crit:150},wait_sessions:{warn:1.5,crit:2.5},wait_ratio:{warn:2,crit:3},evict_ratio:{warn:3,crit:6},archive_ready:{warn:10,crit:50},red_hold:{warn:30,crit:30},incident_open:{warn:5,crit:5},incident_close:{warn:15,crit:15},repl_lag:{warn:30,crit:300},slot_pct:{warn:50,crit:80},backlog_pct:{warn:30,crit:60},xmin_hours:{warn:1,crit:6},xid_pct:{warn:50,crit:75}};
function CR(name){const e=CRIT&&CRIT.effective||{},n=name!=null?name:curInst();return e[n]||Object.values(e)[0]||CRDEF}
const crHold=()=>CR().red_hold.warn*1000;
async function loadCrit(){const j=await fetch('/api/criteria',{cache:'no-store'}).then(r=>r.ok?r.json():null).catch(()=>null);if(j){CRIT=j;CRE=null}}
const CRSC=[[2,L('web.cr_s1')],[1.5,L('web.cr_s2')],[1,L('web.cr_s3')],[.75,L('web.cr_s4')],[.5,L('web.cr_s5')]];
const CRG={load:L('web.cr_g_load'),time:L('web.cr_g_time'),repl:L('web.cr_g_repl'),health:L('web.cr_g_health')};
const CRU={'%':'%',sessions:L('web.cr_u_ses'),x:L('web.cr_u_x'),files:L('web.cr_u_files'),s:L('web.cr_u_s'),h:L('web.cr_u_h')};
function crEdit(){if(!CRE&&CRIT)CRE={scale:CRIT.scale,values:JSON.parse(JSON.stringify(CRIT.values||{})),servers:JSON.parse(JSON.stringify(CRIT.servers||{}))};return CRE}
const crLayer=()=>{const e=crEdit();if(!CRS)return e;return e.servers[CRS]=e.servers[CRS]||{values:{}}};
function crEff(d){const e=crEdit(),sv=CRS?e.servers[CRS]||{}:null,pick=f=>{const a=sv&&sv.values&&sv.values[d.key],b=e.values[d.key];return a&&a[f]!=null?a[f]:b&&b[f]!=null?b[f]:null};
 const sc=d.fixed?1:(sv&&sv.scale!=null?sv.scale:e.scale||1),w=pick('warn')??d.warn,c=d.single?w:Math.max(pick('crit')??d.crit,w);return[w*sc,c*sc]}
const fmtC=v=>(Math.round(v*100)/100).toString();
function paneCrit(){if(!CRIT)return `<p class="muted">${L('web.out_9')}</p>`;const e=crEdit(),ly=crLayer(),adm=ROLE==='admin',dis=adm?'':' disabled';
 const sc=CRS?(ly.scale!=null?ly.scale:null):e.scale,scv=sc??e.scale;
 const scope=CRIT.pro&&liveInsts().length>1?`<label class="fld"><span>${L('web.cr_scope')}</span><select id="crS"><option value="">${L('web.cr_all')}</option>${liveInsts().map(x=>`<option value="${esc(x.name)}"${CRS===x.name?' selected':''}>${esc(dispName(x))}${e.servers[x.name]?' *':''}</option>`).join('')}</select></label>`:'';
 const pre=CRSC.map(([v,l])=>`<button class="btn${Math.abs(scv-v)<1e-6&&(sc!=null||!CRS)?' on':''}" data-crsc="${v}"${dis}>${l} ×${v}</button>`).join('');
 const grp=g=>CRIT.defs.filter(d=>d.group===g).map(d=>{const mine=(ly.values||{})[d.key]||{},[w,c]=crEff(d),u=CRU[d.unit]||d.unit,inp=(f,v)=>`<input type="number" step="any" min="0" data-cr="${d.key}" data-crf="${f}" value="${v??''}" placeholder="${f==='warn'?d.warn:d.crit}"${dis}>`;
  return `<tr><td><b>${esc(d.label)}</b>${d.fixed?` <span class="chip">${L('web.cr_fixed')}</span>`:''}<small>${esc(d.desc)}</small></td><td class="num">${d.single?fmtC(d.warn):`${fmtC(d.warn)} / ${fmtC(d.crit)}`} ${u}</td>
  <td class="crin">${inp('warn',mine.warn)}${d.single?'':inp('crit',mine.crit)}</td><td class="num"><b>${d.single?fmtC(w):`<span class="tw">${fmtC(w)}</span> / <span class="tc">${fmtC(c)}</span>`}</b> ${u}</td>
  <td>${adm&&(mine.warn!=null||mine.crit!=null)?`<button class="btn" data-crrst="${d.key}">${L('web.cr_reset')}</button>`:''}</td></tr>`}).join('');
 return `<p class="muted">${L('web.cr_note')}</p>${adm?'':`<p class="why">${L('web.body_2')}</p>`}
 <div class="crtop">${scope}<div class="fld"><span>${CRS?L('web.cr_srv_scale'):L('web.cr_scale')}</span><div class="seg">${pre}</div>
 <span class="crsc"><input type="number" id="crX" step="0.05" min="${CRIT.scale_min}" max="${CRIT.scale_max}" value="${sc??''}" placeholder="${CRS?L('web.cr_follow',{v:e.scale}):'1'}"${dis}>${CRS&&ly.scale!=null&&adm?`<button class="btn" data-crsc="">${L('web.cr_follow_b')}</button>`:''}</span></div></div>
 <div class="crtw"><table class="crt"><thead><tr><th>${L('web.cr_h_ind')}</th><th>${L('web.cr_h_def')}</th><th>${CRS?L('web.cr_h_srv'):L('web.cr_h_mine')}</th><th>${L('web.cr_h_eff')}</th><th></th></tr></thead>
 ${Object.keys(CRG).map(g=>`<tbody><tr class="crg"><td colspan="5">${CRG[g]}</td></tr>${grp(g)}</tbody>`).join('')}</table></div>
 ${adm?`<div class="acts"><button class="btn pri" data-crsave="1">${L('web.cr_save')}</button><button class="btn" data-crundo="1">${L('web.cr_undo')}</button></div><p class="muted"><small>${L('web.cr_after')}</small></p>`:''}`}
document.addEventListener('input',e=>{const t=e.target;if(t.dataset&&t.dataset.cr){const ly=crLayer(),k=t.dataset.cr,f=t.dataset.crf;ly.values=ly.values||{};const v=t.value===''?null:+t.value;const o=ly.values[k]=ly.values[k]||{};if(v==null)delete o[f];else o[f]=v;if(o.warn==null&&o.crit==null)delete ly.values[k];crLive(k)}
 else if(t.id==='crX'){const ly=crLayer(),v=t.value===''?null:+t.value;if(CRS)ly.scale=v==null?undefined:v;else CRE.scale=v==null?1:v;document.querySelectorAll('[data-cr]').forEach(i=>crLive(i.dataset.cr))}});
/* the applied column follows the typing without rebuilding the inputs */
function crLive(k){const d=CRIT.defs.find(x=>x.key===k),row=document.querySelector(`[data-cr="${k}"]`);if(!d||!row)return;const td=row.closest('tr').children[3],[w,c]=crEff(d),u=CRU[d.unit]||d.unit;td.innerHTML=`<b>${d.single?fmtC(w):`<span class="tw">${fmtC(w)}</span> / <span class="tc">${fmtC(c)}</span>`}</b> ${u}`}
document.addEventListener('change',e=>{if(e.target.id==='crS'){CRS=e.target.value;pane()}});
document.addEventListener('click',async e=>{const b=e.target.closest('[data-crsc],[data-crrst],[data-crsave],[data-crundo]');if(!b)return;const d=b.dataset;
 if(d.crsc!=null){const ly=crLayer();if(CRS)ly.scale=d.crsc===''?undefined:+d.crsc;else CRE.scale=+d.crsc;pane();return}
 if(d.crrst){delete (crLayer().values||{})[d.crrst];pane();return}
 if(d.crundo){CRE=null;pane();return}
 if(d.crsave){const e2=crEdit(),servers={};Object.entries(e2.servers).forEach(([n,l])=>{if(l.scale!=null||Object.keys(l.values||{}).length)servers[n]={scale:l.scale??undefined,values:l.values||{}}});
  const j=await api('PUT','/api/criteria',{scale:e2.scale,values:e2.values,servers});if(j){CRIT=j;CRE=null;note(L('web.cr_saved'),'info');pane()}}});
/* overview: replication between the watched servers, joined by host:port (a standby's WAL sender, a subscription's publisher).
   Standbys and subscribers that are not watched here show as plain leaves. */
const LOCALH=new Set(['localhost','127.0.0.1','::1','']);
// a Unix socket directory (host=/var/run/postgresql) is this machine too
const akey=(h,p)=>{const x=String(h||'').toLowerCase();return `${LOCALH.has(x)||x.startsWith('/')?'local':x}:${p||5432}`};
function ovRepl(ls){const up=ls.filter(x=>x.repl&&x.repl.replicas),any=up.some(x=>x.repl.replicas.length||x.repl.upstream||(x.repl.subs||[]).length);if(!any)return'';
 const by={},kids={},ext={},parent={};up.forEach(x=>by[akey(x.repl.host,x.repl.port)]=x);
 const add=(p,c)=>{(kids[p]=kids[p]||[]).push(c)};
 const extNode=(h,p)=>{const k='ext:'+akey(h,p);ext[k]=ext[k]||{ext:true,name:!h?L('web.rt_unknown'):window.SHOW_ADDR?`${h}:${p||5432}`:L('web.rt_ext'),k};return k};
 const used=new Set();
 up.forEach(x=>{const u=x.repl.upstream;if(x.repl.in_recovery&&u){const p=by[akey(u.host,u.port)],pk=p?'i:'+p.name:extNode(u.host,u.port);parent[x.name]=pk;
   let r=null;if(p){r=p.repl.replicas.find((y,i)=>!used.has(p.name+i)&&y.kind!=='logical'&&(akey(y.addr,x.repl.port)===akey(x.repl.host,x.repl.port)||y.name===x.name));if(r)used.add(p.name+p.repl.replicas.indexOf(r))}
   add(pk,{inst:x,kind:'physical',ms:r?r.lag_ms:u.age_ms,b:r?r.lag_bytes:u.backlog,state:u.status==='streaming'?(r?r.state:'streaming'):u.status})}
  // the publisher: by the subscription's address, or (conninfo unreadable without superuser) by the logical sender of the same name
  (x.repl.subs||[]).forEach(sb=>{const byName=()=>{const c=up.filter(y=>y!==x&&y.repl.replicas.some(r=>r.kind==='logical'&&r.name===sb.name));return c.length===1?c[0]:null};
   const p=sb.host?by[akey(sb.host,sb.port)]:byName(),pk=p?'i:'+p.name:extNode(sb.host,sb.port);
   if(p){const i=p.repl.replicas.findIndex((y,j)=>!used.has(p.name+j)&&y.kind==='logical'&&y.name===sb.name);if(i>=0)used.add(p.name+i)}
   add(pk,{inst:x,kind:'logical',ms:sb.age_ms,sub:sb,state:!sb.enabled?'disabled':sb.running?'streaming':'stopped'})})});
 up.forEach(x=>x.repl.replicas.forEach((r,i)=>{if(used.has(x.name+i))return;add('i:'+x.name,{leaf:r.name||(window.SHOW_ADDR&&r.addr)||'walreceiver',addr:r.addr,kind:r.kind||'physical',ms:r.lag_ms,b:r.lag_bytes,state:r.state,sync:r.sync})}));
 const lv=e=>e.state!=='streaming'?'crit':e.sub&&e.sub.errors?'warn':lagLvl(e.ms),tip=e=>`${e.kind==='logical'?L('web.rt_logical'):L('web.rt_physical')} · ${esc(e.state||'')}${e.sync&&e.sync!=='async'?' · '+esc(e.sync):''} · ${L('web.hl_lag')} ${msTxt(e.ms)}${e.b!=null?' · '+fmtB(e.b):''}${e.sub&&e.sub.errors?' · '+L('web.rt_err',{n:e.sub.errors}):''}`;
 const inode=x=>`<a class="rtn" href="/?instance=${encodeURIComponent(x.name)}" style="--ic:${instColor(x)};--sc:${SK[instKey(x)]}"><i></i><b>${esc(dispName(x))}</b><small>${x.repl.in_recovery?L('web.hl_role_s'):L('web.hl_role_p')}${window.SHOW_ADDR?` · ${esc(x.repl.host)}:${x.repl.port}`:''}</small></a>`;
 const seen=new Set();
 const tree=k=>{if(seen.has(k))return'';seen.add(k);const x=k.startsWith('i:')?up.find(y=>'i:'+y.name===k):null,n=x?inode(x):`<span class="rtn ext"><b>${esc(ext[k].name)}</b><small>${L('web.rt_ext')}</small></span>`;
  const ch=(kids[k]||[]).map(e=>`<div class="rte ${e.kind} l-${lv(e)}"><span class="rtl">${tip(e)}</span>${e.inst?tree('i:'+e.inst.name):`<span class="rtn leaf"><b>${esc(e.leaf)}</b><small>${[window.SHOW_ADDR?esc(e.addr||''):'',L('web.rt_unwatched')].filter(Boolean).join(' · ')}</small></span>`}</div>`).join('');
  return `<div class="rtb">${n}${ch?`<div class="rtc">${ch}</div>`:''}</div>`};
 const roots=[...up.filter(x=>!parent[x.name]).map(x=>'i:'+x.name),...Object.keys(ext)].filter(k=>kids[k]);
 const body=roots.map(tree).join('');
 return `<div class="ovrt"><div class="mh"><span>${L('web.rt_title')}</span><small><span class="rtk physical"></span>${L('web.rt_physical')} <span class="rtk logical"></span>${L('web.rt_logical')}</small></div><div class="rtw">${body}</div></div>`}
async function api(method,url,body){const r=await fetch(url,{method,headers:{'Content-Type':'application/json'},body:body?JSON.stringify(body):undefined}).catch(()=>null);if(!r){note(L('web.r'),'error');return null}
 const j=await r.json().catch(()=>({}));if(!r.ok){note(j.error||`${L('web.j',{status:r.status})}`,'error');return null}return j}
const instBody=()=>EDI.map(x=>({name:x.name||'',host:x.host||'',port:+x.port||0,dbname:x.dbname||'',user:x.user||'',password:x.password||'',sslmode:x.sslmode||'prefer',sslrootcert:x.sslrootcert||''}));
async function saved(j){if(!j)return;note(j.message+(j.notes&&j.notes.length?' '+j.notes.join(' · '):''),'info');SVE={};EDI=null;LICT='';loadSrv()}
// In-page confirm: native confirm() is blocked or auto-cancelled in some embedded browsers.
function askOk(msg,ok){return new Promise(res=>{const b=document.createElement('div');b.className='dlgb ask';
 b.innerHTML=`<div class="dlg" role="alertdialog" aria-modal="true"><p>${esc(msg)}</p><div class="askb"><button class="btn" data-a="0">${L('web.ask_cancel')}</button><button class="btn pri${ok?' dng':''}" data-a="1">${esc(ok||L('web.ask_ok'))}</button></div></div>`;
 const done=v=>{document.removeEventListener('keydown',key,true);b.remove();res(v)};
 const key=e=>{if(e.key==='Escape'){e.stopPropagation();done(false)}else if(e.key==='Enter'){e.preventDefault();done(true)}};
 b.addEventListener('click',e=>{e.stopPropagation();const x=e.target.closest('[data-a]');if(x)done(x.dataset.a==='1');else if(e.target===b)done(false)});
 document.addEventListener('keydown',key,true);document.body.appendChild(b);b.querySelector('[data-a="1"]').focus()})}
async function restartNow(){if(!await askOk(L('web.restartNow')))return;if(!await api('POST','/api/restart'))return;note(L('web.restartNow_2'),'info');
 const t0=Date.now();await new Promise(r=>setTimeout(r,1500));for(;;){const r=await fetch('/healthz',{cache:'no-store'}).catch(()=>null);if(r&&r.status<500){location.reload();return}if(Date.now()-t0>60000){note(L('web.r_2'),'error');return}await new Promise(r=>setTimeout(r,1000))}}
document.addEventListener('input',e=>{const t=e.target;if(t.dataset.inst!=null&&EDI){EDI[+t.dataset.inst][t.dataset.f]=t.value}else if(t.dataset.sv)SVE[t.dataset.sv]=t.value;else if(t.id==='licT')LICT=t.value});
document.addEventListener('change',e=>{const t=e.target;if(t.dataset.inst!=null&&EDI)EDI[+t.dataset.inst][t.dataset.f]=t.value;
 if(t.dataset.urole){api('POST','/api/users',{name:t.dataset.urole,role:t.value}).then(j=>{if(j)note(L('web.t'),'info');loadUsers()})}});
document.addEventListener('click',e=>{const f=e.target.closest('[data-crfocus]');if(f){const k=f.dataset.crfocus;setTimeout(()=>{const i=document.querySelector(`[data-cr="${k}"]`);if(i){const tr=i.closest('tr');tr.scrollIntoView({block:'center'});tr.classList.add('flash');setTimeout(()=>tr.classList.remove('flash'),2000);i.focus()}},300)}});
document.addEventListener('click',e=>{if(e.target.closest('[data-layreset]')){layReset();note(L('web.lay_done'))}const t=e.target.closest('[data-themepick]');if(t){setTheme(t.dataset.themepick,true);pane()}
 const sp=e.target.closest('[data-secpick]');if(sp&&!sp.disabled&&!sp.classList.contains('on')){secPut({[sp.dataset.secpick]:sp.dataset.v==='1'})}
 const ss=e.target.closest('[data-secsave]');if(ss){if(ss.dataset.secsave==='idle')secPut({idle_minutes:Math.max(0,Math.round(+$('secIdle').value||0))});else secPut({trusted_proxies:$('secProx').value})}
 const lg=e.target.closest('[data-langpick]');if(lg&&!lg.disabled&&lg.dataset.langpick!==window.LANG_CUR){fetch('/api/settings/language',{method:'PUT',headers:{'content-type':'application/json'},body:JSON.stringify({code:lg.dataset.langpick})}).then(r=>r.json().catch(()=>({}))).then(j=>{if(j&&j.ok)location.reload();else note(j&&j.error||'language')})}});
document.addEventListener('click',async e=>{const b=e.target.closest('[data-gs],[data-svsave],[data-restart],[data-test],[data-addi],[data-rmi],[data-savei],[data-licsave],[data-licclear],[data-uadd],[data-udel],[data-pw]');if(!b)return;const d=b.dataset;
 if(d.gs){GS=d.gs;if(GS!=='c'&&!SRV)loadSrv();if(GS==='a')loadUsers();pane();return}
 if(d.restart){restartNow();return}
 if(d.svsave){const values={};SRV.fields.filter(f=>f.group===d.svsave).forEach(f=>{if(SVE[f.key]!=null)values[f.key]=SVE[f.key]});if(!Object.keys(values).length){note(L('web.values'),'info');return}saved(await api('PUT','/api/settings/server',{values}));return}
 if(d.addi){EDI.push({name:'',host:'',port:5432,dbname:'postgres',user:'xray_mon',password:'',sslmode:'prefer',sslrootcert:'',has_password:false});if(EDI.length===2&&!EDI[0].name)EDI[0].name='db1';if(MLAB)MLAB.push('');paneAndDlg();return}
 if(d.rmi){EDI.splice(+d.rmi,1);if(MLAB)MLAB.splice(+d.rmi,1);TESTR={};paneAndDlg();return}
 if(d.test){const i=+d.test;TESTR[i]=[{ok:true,text:L('web.i_3')}];paneAndDlg();const j=await api('POST','/api/settings/test',{instance:instBody()[i]});TESTR[i]=j?j.lines:[{ok:false,text:L('web.j_2')}];paneAndDlg();return}
 if(d.savei){saved(await api('PUT','/api/settings/server',{instances:instBody()}));return}
 if(d.licsave){if(!LICT.trim()){note(L('web.j_3'),'error');return}saved(await api('PUT','/api/settings/server',{licence_text:LICT}));return}
 if(d.licclear){saved(await api('PUT','/api/settings/server',{licence_clear:true}));return}
 if(d.uadd){const j=await api('POST','/api/users',{name:$('nuN').value.trim(),role:$('nuR').value,password:$('nuP').value});if(j){note(L('web.j_4'),'info');$('nuN').value='';$('nuP').value='';loadUsers()}return}
 if(d.udel){if(!await askOk(`${d.udel} ${L('web.j_5')}`,L('web.ask_del')))return;if(await api('DELETE','/api/users/'+encodeURIComponent(d.udel)))loadUsers();return}
 if(d.pw){const j=await api('POST','/api/password',{current:$('pwC').value,new:$('pwN').value});if(j){note(L('web.j_6'),'info');setTimeout(()=>location.href='/login.html',1500)}return}});
document.addEventListener('click',async e=>{const b=e.target.closest('[data-preset],[data-apply],[data-getset]');if(!b)return;
 if(b.dataset.getset){SET=null;pane();wsSend({type:'get_settings'});return}
 if(b.dataset.preset){const [n,,v]=PRESETS[+b.dataset.preset];if(!SET.can_apply){const i=+b.dataset.preset;PRESQL=PRESQL===i?null:i;pane();return}
  if(!await askOk(`${L('web.b_2',{n})}`))return;
  wsSend({type:'set_pg_settings',values:Object.entries(v).map(([k,x])=>[k,String(x)])});return}
 if(b.dataset.apply){const ch=[],bad=[];
  for(const i of document.querySelectorAll('[data-set]')){const o=SET.pg.find(x=>x.name===i.dataset.set);if(!o)continue;let v=i.value.trim();
   if(i.dataset.ms){const n=Number(v);if(v===''||!isFinite(n)){bad.push(`${SLAB[o.name]||o.name}${L('web.n')}`);continue}const m=Math.round(n*1000);if(Math.abs(n*1000-m)>1e-6){bad.push(`${SLAB[o.name]||o.name}${L('web.m_3')}`);continue}v=String(m)}
   if(v!==o.value)ch.push([o.name,v])}
  if(bad.length){note(L('web.m_4')+bad.join(', '),'error');return}
  if(!ch.length){note(L('web.values'),'info');return}wsSend({type:'set_pg_settings',values:ch})}});

/* ---------- control ---------- */
const playIcon=()=>patch($('play'),(mode==='live'||playing)?'<svg viewBox="0 0 14 14"><rect x="2" y="1" width="3.5" height="12" rx="1"/><rect x="8.5" y="1" width="3.5" height="12" rx="1"/></svg>':'<svg viewBox="0 0 14 14"><path d="M3 1.5v11l9.5-5.5z"/></svg>');
function setMode(m){mode=m;$('state').className='state'+(m==='live'?'':' rep');$('play').setAttribute('aria-label',m==='live'||playing?L('web.setMode'):L('web.out_12'));playIcon();tlDirty=true}
// The history kept in memory (HS seconds, from the server) replays: click to seek, pause, drag a
// range that loops (then the speed can change). With stored history past periods replay too.
const PRO=()=>EDITION==='pro';let LOOP=null;
function setLoop(l){LOOP=l;playing=true;spdUi();seek(l.a)}
function clearLoop(){if(!LOOP&&speed===1)return;LOOP=null;speed=1;spdUi();tlDirty=true}
function spdUi(){const b=$('spd');b.textContent=speed+'×';b.disabled=!LOOP;b.title=LOOP?'':L('web.spd_off')}
function editionUi(){spdUi()}
/* the edition badge, only with a licence */
function editionBadge(){const b=$('edition');b.textContent='PRO';b.classList.toggle('pro',PRO());b.classList.toggle('hidden',!PRO())}
function seek(t,keep){
 T=Math.max(now-HS,Math.min(now,t));if(!keep)playing=true;setMode(T>=now-.01&&playing?'live':'rep');sync();slow()}
function select(pid){toDash();sel=pid;tab='s';const s=S.find(x=>x.pid===pid);let i=segIdx(s,now);while(i>0&&!s.segs[i-1].idle&&s.segs[i-1].a>now-HS+10)i--;LOOP=null;speed=1;spdUi();seek(Math.min(now-3,s.segs[i].a-1))}
function stepState(dir){if(sel==null){seek(T+dir*10,true);return}const s=S.find(x=>x.pid===sel);const k=Math.max(0,Math.min(s.segs.length-1,s.cur+dir));playing=false;seek(s.segs[k].a+.001,true)}
document.addEventListener('click',e=>{const b=e.target.closest('[data-pid],[data-seek],[data-node],[data-unsel],[data-step],[data-cov],[data-tab],[data-range],[data-arch]');if(!b)return;
 if(b.dataset.arch){const v=$('archAt').value,len=+$('archLen').value;if(!v)return;const st=new Date(v).getTime()-(skew||0);if(!(st>0))return;archWait=true;pane();wsSend({type:'query_sessions',start_ms:st,end_ms:st+len*60e3});return}
 if(b.dataset.range){const h=+b.dataset.range,end=Date.now()-(skew||0);RGK=b.dataset.range;startRange(end-h*3600e3,end);return}
 if(b.dataset.tab){const k=b.dataset.tab;if(k==='s'){toDash();tab=k;pane()}else go(k);return}if(b.dataset.cov){showCov=!showCov;pane();return}
 if(b.dataset.unsel){sel=null;tlDirty=true;slow();return}if(b.dataset.step){stepState(+b.dataset.step);return}
 if(b.dataset.node){selNode=b.dataset.node;if(SCREEN!=='n')go('n');else pane();return}if(b.dataset.seek){seek(+b.dataset.seek-.3);return}select(+b.dataset.pid)});
cv.addEventListener('click',e=>{if(dragMoved){dragMoved=false;return}const r=cv.getBoundingClientRect(),x=e.clientX-r.left,y=e.clientY-r.top;const rp=rpAt(x,y);if(rp){selNode='rp:'+rp.k;go('n');return}const n=N.find(n=>!n.hide&&x>=n.x&&x<=n.x+n.w&&y>=n.y&&y<=n.y+n.h+8);if(n){selNode=n.id;go('n')}else if(selNode||sel!=null){selNode=null;sel=null;tlDirty=true;slow()}});
cv.addEventListener('mousemove',e=>{const r=cv.getBoundingClientRect(),x=e.clientX-r.left,y=e.clientY-r.top;const h=N.find(n=>x>=n.x&&x<=n.x+n.w&&y>=n.y&&y<=n.y+n.h);hoverNode=GM&&h?h.id:null;cv.style.cursor=dragN?'grabbing':h?(GM?'grab':'pointer'):rpAt(x,y)?'pointer':'default'});
cv.addEventListener('mouseleave',()=>{hoverNode=null});
document.querySelectorAll('#viewSeg button').forEach(b=>b.onclick=()=>{svClose();if(b.dataset.view==='graph'&&GM)N.forEach(n=>{n.pin=null});setView(b.dataset.view==='graph')});setView(GM);
// graph view: drag a node to move it (the others follow through the links)
let dragAt=null;
cv.addEventListener('pointerdown',e=>{if(!GM)return;const r=cv.getBoundingClientRect(),x=e.clientX-r.left,y=e.clientY-r.top;const n=N.find(n=>x>=n.x&&x<=n.x+n.w&&y>=n.y&&y<=n.y+n.h);if(!n)return;dragN=n;dragAt=[x,y];dragMoved=false;cv.setPointerCapture(e.pointerId)});
cv.addEventListener('pointermove',e=>{if(!dragN)return;const r=cv.getBoundingClientRect(),x=e.clientX-r.left,y=e.clientY-r.top;if(!dragMoved&&Math.hypot(x-dragAt[0],y-dragAt[1])<4)return;dragMoved=true;heat=.6;dragN.gx=Math.max(GB.x0,Math.min(GB.x1,x));dragN.gy=Math.max(GB.y0,Math.min(GB.y1,y));dragN.ax=dragN.gx;dragN.ay=dragN.gy;dragN.pin=[dragN.gx,dragN.gy];cv.style.cursor='grabbing'});
cv.addEventListener('pointerup',()=>{dragN=null});
$('play').onclick=()=>{if(mode==='live'){playing=false;setMode('rep')}else{playing=!playing;setMode(playing&&T>=now-.01?'live':'rep')}slow()};
const SP=[.5,1,2,4,8];$('spd').onclick=()=>{if(!LOOP)return;speed=SP[(SP.indexOf(speed)+1)%SP.length];spdUi()};
$('live').onclick=()=>{clearLoop();if(ARCH&&typeof exitArchive==='function'){exitArchive();return}playing=true;T=now;setMode('live');sync();slow()};

// Click to jump there, drag to pick a range and open the session analysis for it, Shift+drag to loop the range.
let drag=null,dragL=null;const tlAt=e=>{const r=tl.getBoundingClientRect();return Math.max(now-HS,Math.min(now,now-HS+(e.clientX-r.left)/r.width*HS))};
tl.addEventListener('pointerdown',e=>{drag={x:e.clientX,t:tlAt(e),moved:false,loop:e.shiftKey};dragL=null;tl.setPointerCapture(e.pointerId)});
tl.addEventListener('pointermove',e=>{if(!drag)return;if(!drag.moved&&Math.abs(e.clientX-drag.x)<5)return;drag.moved=true;const t=tlAt(e);dragL={a:Math.min(drag.t,t),b:Math.max(drag.t,t)};tlDirty=true});
tl.addEventListener('pointerup',e=>{if(!drag)return;const d=drag,l=dragL;drag=null;dragL=null;
 if(d.moved&&l&&l.b-l.a>=1){if(d.loop||e.shiftKey){setLoop(l);return}clearLoop();go('sv',{a:msOf(l.a),b:msOf(l.b)});return}
 clearLoop();const t=tlAt(e),hit=incidents.find(i=>Math.abs(t-i.a)<300*8/TW);seek(hit?hit.a-1:t)});

/* ---------- command palette ---------- */
let pItems=[],pOn=0;
function pBuild(q){q=q.trim().toLowerCase();const it=[];
 it.push({l:ARCH?L('web.it'):L('web.it_2'),s:L('web.it_3'),f:()=>$('live').click()},{l:showCov?L('web.it_4'):L('web.it_5'),s:L('web.it_3'),f:()=>{showCov=!showCov;GS='c';go('g');const cs=$('covSec');if(cs)cs.scrollIntoView({block:'start'})}},{l:L('web.it_6'),s:L('web.it_3'),f:()=>{$('insp').classList.remove('off');layout()}});
 if(typeof paletteStored==='function')paletteStored(it);
 incidents.slice().reverse().forEach(i=>it.push({l:`${i.g.n} ${L('web.end_5')} ${fmtS(i.a)}${i.open?L('web.end_4'):''}`,s:`${Math.round(i.b-i.a)}${L('web.end_6',{pk:i.pk})}${i.srv&&i.srv.blocker?' · '+i.srv.blocker:''}`,f:()=>seek(i.a-1)}));
 S.filter(s=>!s.goneAt).forEach(s=>it.push({l:`PID ${s.pid} · ${s.app}`,s:L('web.q_14'),f:()=>select(s.pid)}));N.forEach(n=>it.push({l:`${n.n}`,s:R[RI[n.r]].n+L('web.end_7'),f:()=>{selNode=n.id;if(SCREEN!=='n')go('n');else pane()}}));
 pItems=q?it.filter(x=>(x.l+' '+x.s).toLowerCase().includes(q)):it;pOn=0;pRender()}
function pRender(){$('plist').innerHTML=pItems.slice(0,40).map((x,i)=>`<li class="${i===pOn?'on':''}" data-pi="${i}"><span>${esc(x.l)}</span><small>${esc(x.s)}</small></li>`).join('')||`<li><span class="muted">${L('web.pRender')}</span></li>`}
function pOpen(){$('pal').classList.add('on');$('pin').value='';pBuild('');$('pin').focus()}
function pClose(){$('pal').classList.remove('on')}
$('kbtn').onclick=pOpen;$('pin').addEventListener('input',e=>pBuild(e.target.value));
$('plist').addEventListener('click',e=>{const li=e.target.closest('[data-pi]');if(li){const x=pItems[+li.dataset.pi];pClose();x.f()}});
$('pal').addEventListener('click',e=>{if(e.target.id==='pal')pClose()});
addEventListener('keydown',e=>{const pal=$('pal').classList.contains('on');
 if((e.metaKey||e.ctrlKey)&&e.key.toLowerCase()==='k'){e.preventDefault();pal?pClose():pOpen();return}
 if(pal){if(e.key==='Escape')pClose();else if(e.key==='ArrowDown'){pOn=Math.min(pItems.length-1,pOn+1);pRender();e.preventDefault()}else if(e.key==='ArrowUp'){pOn=Math.max(0,pOn-1);pRender();e.preventDefault()}else if(e.key==='Enter'&&pItems[pOn]){const x=pItems[pOn];pClose();x.f()}return}
 if(SV.open)return;if(e.target.closest('input'))return;if(e.key==='/'){e.preventDefault();pOpen()}else if(e.code==='Space'){e.preventDefault();$('play').click()}else if(e.key==='Escape')$('live').click();
 else if(e.key==='ArrowLeft'||e.key==='ArrowRight'){const d=e.key==='ArrowLeft'?-1:1;e.preventDefault();e.shiftKey?stepState(d):(playing=false,seek(T+d,true))}});

/* ---------- loop ---------- */
let hold=0;addEventListener('pointerdown',()=>hold=1,true);addEventListener('pointerup',()=>setTimeout(()=>hold=0,120),true);
function slow(){analyse();if(!hold){finding();pane()}if(!LIVE)hostSim();const down=mode==='live'&&!ARCH&&stale();$('state').classList.toggle('down',down);$('stateT').textContent=ARCH?`${L('web.down_2',{v:fmtDate(ARCH.start_ms)})} ${playing?L('web.down'):L('web.setMode')}`:down?(dataAge>0?`${L('web.down_3',{v:Math.round(dataAge/1000)})}`:L('web.down_4')):mode==='live'?L('web.down_5'):`${playing?L('web.down'):L('web.setMode')} ${L('web.down_6',{v:Math.round(now-T)})}`;$('when').textContent=fmt(T);playIcon()}

let last=performance.now(),acc=0,tacc=0,dacc=0,pacc=0,clock=0;
function frame(ts){const dt=Math.min(.1,(ts-last)/1000);last=ts;clock+=dt;if(relayout){relayout=false;layout();rebuildHist()}if(!ARCH)now+=dt;extend(now+2);
 while(hist[hist.length-1].t+STEP<=now){const t=hist[hist.length-1].t+STEP;hist.push({t,c:sampleAt(t)});tlDirty=true}while(hist.length>HB+1)hist.shift();
 if(mode==='live'&&!ARCH){advance(now);T=now}else if(playing&&LOOP){if(LOOP.b<now-HS){clearLoop()}else{LOOP.a=Math.max(LOOP.a,now-HS);const T1=T+dt*speed;if(T1>=LOOP.b||T1<LOOP.a){T=LOOP.a;sync()}else{advance(T1);T=T1}}}
 else if(playing){const T1=Math.min(now,T+dt*speed);advance(T1);T=T1;if(T>=now-.01){if(ARCH){playing=false;setMode('rep')}else setMode('live')}}
 if(T<now-300){T=now-300;sync()}
 pacc+=dt;if(pacc>30&&!ARCH){pacc=0;if(LIVE){S=S.filter(s=>!(s.goneAt<now-HS-20));byPid.clear();S.forEach(s=>byPid.set(s.pid,s))}S.forEach(s=>{let k=0;while(k<s.segs.length-2&&s.segs[k].b<now-HS-20)k++;if(k){s.segs.splice(0,k);s.cur=Math.max(0,s.cur-k)}})}
 dacc+=dt;if(dacc>1){dacc=0;detect()}
 if(W>0&&N[0].w){if(GM)simStep(dt);draw(dt,clock)}tacc+=dt;if((tacc>.1||tlDirty)&&TW>0){tacc=0;tlDirty=false;drawTl()}
 acc+=dt;if(acc>.25){acc=0;slow()}requestAnimationFrame(frame)}

/* ---------- live feed ---------- */
const byPid=new Map();
const KIND={'client':'c','autovacuum worker':'av','autovacuum launcher':'av','background writer':'bgw','checkpointer':'ckpt','io worker':'iow','walwriter':'walw','walsender':'wsnd'};
function feed(f){const t=tOf(f.ts_ms);RH.push([t,f.evict_s,f.archive_ready,f.run_queue||0]);while(RH.length>1&&RH[0][0]<now-330)RH.shift();
 if(f.cpu){const m=new Map();for(const p of f.cpu){m.set(p.pid,p);if(p.wait!=null)CPUW=true}CPUH.push([t,m]);while(CPUH.length>1&&CPUH[0][0]<now-330)CPUH.shift()}
 for(const u of f.upsert){let s=byPid.get(u.pid);if(!s){s={pid:u.pid,app:u.app,kind:KIND[u.kind]||'bg',bg:u.kind==='client'?0:1,segs:[{a:-1e9,b:t,n:'cl.read',ev:'',act:false,idle:1,gone:1,pre:1}],cur:0,t:0};S.push(s);byPid.set(u.pid,s)}else s.app=u.app;if(u.db)s.db=u.db;if(u.usr)s.usr=u.usr;if(u.addr)s.addr=u.addr;
  const last=s.segs[s.segs.length-1];if(last)last.b=t;s.goneAt=undefined;s.q=u.q||null;
  s.segs.push({a:t,b:Infinity,n:NI[u.node]!=null||ensureAuto(u.node)?u.node:'q.exec',ev:u.itx?'idle in transaction':(u.ev||(u.act?L('web.i'):L('web.el_3'))),act:u.act||u.itx,itx:u.itx?1:0,idle:!u.act&&!u.itx?1:0,blk:u.blk&&u.blk.length?u.blk[0]:undefined,q:u.q||null})}
 for(const pid of f.gone){const s=byPid.get(pid);if(!s||s.goneAt!=null)continue;const last=s.segs[s.segs.length-1];if(last)last.b=t;s.segs.push({a:t,b:Infinity,n:'cl.read',ev:L('web.last'),act:false,gone:1,idle:1});s.goneAt=t}
 if(t>now)now=t}
/* ---------- node aggregates and session paths from the server (live) ---------- */
let FLOW=null,PATH=null,pathAsk=0;
const liveFlow=()=>LIVE&&mode==='live'&&!ARCH&&FLOW&&!stale();
const nShort=id=>{const n=nodeOf(id);return n?n.s:id};
function flowHtml(id){const a=FLOW.nodes.find(x=>x.id===id)||{now:0,avg:0,peak:0};const w=Math.round(FLOW.window_ms/1000);
 const mv=(l,f,k)=>{const xs=FLOW.moves.filter(f).slice(0,4);return xs.length?`<div class="rows">${xs.map(m=>`<div>${l} ${esc(nShort(m[k]))} <span class="muted">${m.per_s.toFixed(1)}${L('web.xs',{count:m.count})}</span></div>`).join('')}</div>`:''};
 return `<h3>${L('web.xs_2',{w})}</h3><p>${L('web.paneLic_7')} <b>${a.now}</b>${L('web.xs_3',{v:a.avg.toFixed(1),peak:a.peak})}</p>${mv('←',m=>m.b===id,'a')}${mv('→',m=>m.a===id,'b')}`}
function pathHtml(pid){const t=Date.now();if(t-pathAsk>1000){pathAsk=t;wsSend({type:'session_path',pid})}
 if(!PATH||PATH.pid!==pid||!PATH.steps.length)return '';
 return `<h3>${L('web.t_2')}</h3><div class="rows">${PATH.steps.map(x=>`<div>${x.since_before?'… ':''}${esc(nShort(x.node))} <span class="muted">${esc(x.ev||'')} · ${dur(x.dur_ms/1000)}</span></div>`).join('')}</div>`}
/* ---------- user nodes (board.json): only what the extension streams, combined in the browser ----------
   A user node never queries PostgreSQL: it recounts the streamed sessions (node, wait event, app,
   idle in transaction, blocked) or shows one streamed rate. The number of nodes can be limited. */
const BREG=new Set(['cl','q','c','m','s','d','b']);
const UMET=[['active',L('web.un_m_active')],['itx',L('web.un_m_itx')],['blocked',L('web.un_m_blocked')],['evict',L('web.un_m_evict')],['archive',L('web.un_m_archive')],['runq',L('web.un_m_runq')]];
const UONLY=[['',L('web.un_o_any')],['itx',L('web.un_o_itx')],['blocked',L('web.un_o_blocked')]];
const mkUser=d=>({id:'u:'+d.id,r:BREG.has(d.section)?d.section:'us:'+d.section,row:0,n:d.label,s:d.label,src:'user',ev:[],events:[],cov:'measured',covNote:L('web.un_cov'),d:'',auto:false,
 u:Object.assign({},d,{appl:(d.app||'').toLowerCase(),ns:new Set(d.nodes||[]),events:d.events||[]}),x:0,y:0,w:0,h:0,lvl:0,glow:0});
function addUser(){N=N.filter(n=>n.src!=='user');R=R.filter(r=>!r.u);
 const used=new Set(BOARD.nodes.map(d=>d.section)),bi=R.findIndex(r=>r.id==='b');
 R.splice(bi<0?R.length:bi,0,...BOARD.sections.filter(x=>used.has(x.id)).map(x=>({id:'us:'+x.id,n:x.label,u:1})));
 BOARD.nodes.forEach(d=>N.push(mkUser(d)))}
function applyBoard(){addUser();renumber();reindex();sparks.length=0;relayout=true;if(selNode&&!nodeOf(selNode))selNode=null;pane()}
function loadBoard(){fetch('/api/board').then(r=>r.ok?r.json():null).then(j=>{if(j){BOARD=j;applyBoard()}}).catch(()=>{})}
function umatch(d,s,g){if(!g||g.gone)return false;
 if(d.only==='itx'){if(!g.itx)return false}else if(d.only==='blocked'){if(!g.act||g.blk==null)return false}else if(!g.act)return false;
 if(d.appl&&!(s.app||'').toLowerCase().includes(d.appl))return false;
 if(!d.ns.size&&!d.events.length)return true;if(d.ns.has(g.n))return true;
 const ev=g.ev||'';return d.events.some(e=>e.endsWith(':')?ev.startsWith(e):ev===e)}
function umet(m,t,gAt){if(m==='evict')return rate['m.evict'](t);if(m==='archive')return rate['d.arch'](t);if(m==='runq')return LIVE?rhAt(t,3):0;
 let k=0;for(const s of S){const g=gAt(s);if(!g||g.gone)continue;if(m==='active'?g.act&&!s.bg:m==='itx'?g.itx:g.act&&g.blk!=null)k++}return k}
function uvals(c,t,gAt,who){for(const i of UNI){const d=N[i].u;if(d.kind==='metric'){c[i]=umet(d.metric,t,gAt);continue}
 let k=0;for(const s of S){const g=gAt(s);if(umatch(d,s,g)){k++;if(who)who[i].push([s,g])}}c[i]=k}}
function ulvl(n,v,i){const d=n.u;if(d.warn!=null||d.crit!=null)return d.crit!=null&&v>=d.crit?2:d.warn!=null&&v>=d.warn?1:0;
 if(d.kind==='metric')return d.metric==='evict'?(v>3000?2:v>1500?1:0):0;const r=v/Math.max(.4,med(i)+.4);return v>=2.5&&r>=3?2:v>=1.5&&r>=2?1:0}
const nTxt=(n,v)=>n.src==='rate'?fmtRate(n.id,v):n.u&&n.u.kind==='metric'?(n.u.metric==='evict'?fmtRate('m.evict',v):n.u.metric==='runq'?(+v).toFixed(1):String(Math.round(v))):String(Math.round(v*10)/10);
const uCanAdd=()=>BOARD.limit==null||BOARD.nodes.length<BOARD.limit;
function uDesc(d){if(d.kind==='metric')return (UMET.find(x=>x[0]===d.metric)||['',''])[1];
 const p=[];if(d.nodes.length)p.push(d.nodes.map(id=>{const n=nodeOf(id);return n?n.s:id}).join(', '));if(d.events.length)p.push(d.events.join(', '));
 const w=p.length?p.join(' · '):L('web.un_all');return `${w}${d.app?` · ${L('web.un_app')} “${d.app}”`:''} · ${(UONLY.find(x=>x[0]===(d.only||''))||['',''])[1]}`}
function userList(){if(!LIVE)return '';const adm=ROLE==='admin',n=BOARD.nodes.length;
 const cnt=BOARD.limit!=null?`<small>${n}/${BOARD.limit}</small>`:`<small>${n}</small>`;
 return `<h2>${L('web.un_title')} ${cnt}</h2>${BOARD.nodes.length?`<div class="rows">${BOARD.nodes.map(d=>{const x=nodeOf('u:'+d.id);return `<button class="it nd" data-node="u:${esc(d.id)}"><span class="p">${x?nodeDot(x):''}</span><span class="m"><span>${esc(d.label)}</span><span>${esc(uDesc(d))}</span></span><span class="t">${x?esc(nTxt(x,hist.length?avgC(T,4)[NI[x.id]]:0)):''}</span></button>`}).join('')}</div>`:`<p class="muted">${L('web.un_empty')}</p>`}
 ${BOARD.hidden?`<p class="why">${L('web.un_hidden',{n:BOARD.hidden})}</p>`:''}
 ${adm?(uCanAdd()?`<button class="btn" data-unew="1">${L('web.un_new')}</button>`:`<p class="muted"><small>${L('web.un_limit',{n:BOARD.limit})}</small></p>`):''}`}
function paneUser(n){const d=n.u,i=NI[n.id],cur=hist.length?avgC(T,12)[i]:0,sec=R[RI[n.r]];
 const ppl=d.kind==='metric'?'':S.map(s=>[s,s.segs[s.cur]]).filter(([s,g])=>umatch(d,s,g)).map(([s,g])=>`<button class="it" data-pid="${s.pid}"><span class="p">${s.pid}</span><span class="m"><span>${esc(g.itx?'idle in transaction':g.ev)}</span><span>${esc(s.app)}</span></span><span class="t">${dur(T-g.a)}</span></button>`).join('');
 return `<h2>${esc(n.n)} <small>${esc(sec?sec.n:'')}</small></h2><p class="muted">${d.kind==='metric'?L('web.un_kind_m'):L('web.un_kind_s')}: ${esc(uDesc(d))}</p>
 <h3>${L('web.g_10')}</h3><p><b>${esc(nTxt(n,cur))}</b>${d.kind==='metric'?'':L('web.m')} ${d.warn!=null||d.crit!=null?`<span class="muted">· ${L('web.un_lv',{w:d.warn??'—',c:d.crit??'—'})}</span>`:''}</p>
 ${ROLE==='admin'?`<div class="acts"><button class="btn" data-uedit="${esc(d.id)}">${L('web.un_edit')}</button></div>`:''}
 ${d.kind==='metric'?'':`<h3>${L('web.g_9')}</h3>${ppl||`<p class="muted">${L('web.g_8')}</p>`}`}
 <p class="muted"><small>${L('web.un_cov')}</small></p>`}
/* editor dialog */
let UED=null;
function uOpen(id){const d=id?BOARD.nodes.find(x=>x.id===id):null;
 UED=d?{id:d.id,label:d.label,section:d.section,secName:'',kind:d.kind,nodes:d.nodes.slice(),events:d.events.join(', '),app:d.app||'',only:d.only||'',metric:d.metric||'active',warn:d.warn??'',crit:d.crit??'',err:''}
  :{id:null,label:'',section:'q',secName:'',kind:'sessions',nodes:[],events:'',app:'',only:'',metric:'active',warn:'',crit:'',err:''};
 let el=$('unDlg');if(!el){el=document.createElement('div');el.id='unDlg';el.className='dlgb';document.body.appendChild(el)}el.classList.remove('hidden');uRender()}
function uRead(){const el=$('unDlg');if(!el||!UED)return;const v=id=>{const x=$(id);return x?x.value:''};
 UED.label=v('unL');UED.section=v('unS')||UED.section;UED.secName=v('unNS');UED.events=v('unE');UED.app=v('unA');UED.only=v('unO');UED.metric=v('unM')||UED.metric;UED.warn=v('unW');UED.crit=v('unC');
 if(UED.kind==='sessions')UED.nodes=[...el.querySelectorAll('input[data-unode]:checked')].map(x=>x.dataset.unode)}
function uRender(){const el=$('unDlg');if(!el||!UED)return;const e=UED,us=BOARD.sections.find(x=>x.id===e.section);
 const regs=R.filter(r=>!r.u).map(r=>`<option value="${r.id}"${e.section===r.id?' selected':''}>${esc(r.n)}</option>`).join('')
  +BOARD.sections.map(x=>`<option value="${esc(x.id)}"${e.section===x.id?' selected':''}>${esc(x.label)}</option>`).join('')+`<option value="+"${e.section==='+'?' selected':''}>${L('web.un_newsec')}</option>`;
 const showSec=e.section==='+'||!!us;
 const groups=R.filter(r=>!r.u&&r.id!=='b').map(r=>{const ns=N.filter(n=>n.r===r.id&&n.src!=='rate'&&n.src!=='user');if(!ns.length)return'';
  return `<div class="ugrp"><b>${esc(r.n)}</b>${ns.map(n=>`<label><input type="checkbox" data-unode="${esc(n.id)}"${e.nodes.includes(n.id)?' checked':''}> ${esc(n.s)}</label>`).join('')}</div>`}).join('');
 const body=e.kind==='sessions'?`<h3>${L('web.un_where')}</h3><p class="muted"><small>${L('web.un_where_n')}</small></p><div class="ugrid">${groups}</div>
  <label class="fld"><span>${L('web.un_events')}</span><input id="unE" maxlength="800" value="${esc(e.events)}" placeholder="Lock:transactionid, LWLock:"></label>
  <div class="grid2"><label class="fld"><span>${L('web.un_app')}</span><input id="unA" maxlength="60" value="${esc(e.app)}"></label>
  <label class="fld"><span>${L('web.un_state')}</span><select id="unO">${UONLY.map(([k,l])=>`<option value="${k}"${e.only===k?' selected':''}>${l}</option>`).join('')}</select></label></div>`
  :`<label class="fld"><span>${L('web.un_metric')}</span><select id="unM">${UMET.map(([k,l])=>`<option value="${k}"${e.metric===k?' selected':''}>${l}</option>`).join('')}</select></label>`;
 el.innerHTML=`<div class="dlg wide" role="dialog" aria-modal="true"><h2>${e.id?L('web.un_edit'):L('web.un_new')}</h2><p class="muted"><small>${L('web.un_cov')}</small></p>
 <div class="grid2"><label class="fld"><span>${L('web.un_name')}</span><input id="unL" maxlength="30" value="${esc(e.label)}"></label>
 <label class="fld"><span>${L('web.un_section')}</span><select id="unS">${regs}</select></label></div>
 ${showSec?`<label class="fld"><span>${L('web.un_secname')}</span><input id="unNS" maxlength="30" value="${esc(e.secName||(us?us.label:''))}"></label>`:''}
 <div class="seg"><button class="btn${e.kind==='sessions'?' on':''}" data-ukind="sessions">${L('web.un_kind_s')}</button><button class="btn${e.kind==='metric'?' on':''}" data-ukind="metric">${L('web.un_kind_m')}</button></div>
 ${body}
 <div class="grid2"><label class="fld"><span>${L('web.un_warn')}</span><input id="unW" type="number" min="0" step="any" value="${esc(String(e.warn))}"></label>
 <label class="fld"><span>${L('web.un_crit')}</span><input id="unC" type="number" min="0" step="any" value="${esc(String(e.crit))}"></label></div>
 <p class="muted"><small>${L('web.un_lv_n')}</small></p>${e.err?`<p class="why err">${esc(e.err)}</p>`:''}
 <div class="acts sticky">${e.id?`<button class="btn" data-uact="del">${L('web.un_del')}</button>`:''}<button class="btn" data-uact="close">${L('web.ov_close')}</button><button class="btn pri" data-uact="save">${L('web.ov_save')}</button></div></div>`}
function uClose(){UED=null;const el=$('unDlg');if(el)el.classList.add('hidden')}
function uSave(del){uRead();const e=UED;const nodes=BOARD.nodes.slice();let sections=BOARD.sections.map(x=>({id:x.id,label:x.label}));
 if(del){const k=nodes.findIndex(x=>x.id===e.id);if(k>=0)nodes.splice(k,1)}
 else{let sec=e.section;
  if(sec==='+'){if(!e.secName.trim()){e.err=L('web.un_need_sec');uRender();return}sec='s'+Date.now().toString(36);sections.push({id:sec,label:e.secName.trim()})}
  else{const x=sections.find(y=>y.id===sec);if(x&&e.secName.trim())x.label=e.secName.trim()}
  const num=v=>String(v).trim()===''?null:+v;
  const d={id:e.id||'n'+Date.now().toString(36),label:e.label.trim(),section:sec,kind:e.kind,nodes:e.kind==='sessions'?e.nodes:[],
   events:e.kind==='sessions'?e.events.split(',').map(x=>x.trim()).filter(Boolean):[],app:e.kind==='sessions'?e.app.trim():'',only:e.kind==='sessions'?e.only:'',
   metric:e.kind==='metric'?e.metric:'',warn:num(e.warn),crit:num(e.crit)};
  if(!d.label){e.err=L('web.un_need_name');uRender();return}
  const k=nodes.findIndex(x=>x.id===d.id);if(k>=0)nodes[k]=d;else nodes.push(d);e.id=d.id}
 const used=new Set(nodes.map(x=>x.section));sections=sections.filter(x=>used.has(x.id));
 fetch('/api/board',{method:'PUT',headers:{'content-type':'application/json'},body:JSON.stringify({sections,nodes})})
  .then(r=>r.json().then(j=>r.ok?j:Promise.reject(j.error||r.status)))
  .then(j=>{BOARD=j;const id=e.id;uClose();applyBoard();selNode=del?null:'u:'+id;pane()})
  .catch(m=>{e.err=String(m);uRender()})}
document.addEventListener('click',async ev=>{const b=ev.target.closest('[data-unew],[data-uedit],[data-ukind],[data-uact]');if(!b)return;
 if(b.dataset.unew){uOpen(null);return}if(b.dataset.uedit){uOpen(b.dataset.uedit);return}
 if(b.dataset.ukind){uRead();UED.kind=b.dataset.ukind;uRender();return}
 const a=b.dataset.uact;if(a==='close')uClose();else if(a==='save')uSave(false);else if(a==='del'&&await askOk(L('web.un_del_q'),L('web.ask_del')))uSave(true)});
document.addEventListener('change',ev=>{if(ev.target&&ev.target.id==='unS'){uRead();UED.secName='';uRender()}});
/* ---------- catalog: the server's engine map ---------- */
let CAT=null;
const AUTO_R={IO:'s',Lock:'c',LWLock:'c',BufferPin:'m',Client:'cl',Activity:'b'};
const mkNode=c=>({id:c.id,r:c.region,row:c.row,n:c.label,s:c.short,src:c.kind==='auto'?'wait':c.kind,ev:c.sources,events:c.events,cov:c.coverage,covNote:c.coverage_note,d:c.desc,auto:c.auto,x:0,y:0,w:0,h:0,lvl:0,glow:0});
const AFORGOT=new Set();
function applyCatalog(c){if(CAT&&c.rev<=CAT.rev&&c.pg_version===CAT.pg_version)return;CAT=c;
 R=c.regions.map(x=>({id:x.id,n:x.label}));const old={};N.forEach(n=>old[n.id]=n);
 // Nodes only seen in stored replays stay until the next page load.
 // An auto node the server dropped stays while a kept session or a stored replay still uses it;
 // one removed by hand moves its history to query execution.
 S.forEach(s=>s.segs.forEach(g=>{if(AFORGOT.has(g.n))g.n='q.exec'}));AFORGOT.clear();
 const keep=N.filter(n=>n.auto&&!c.nodes.some(x=>x.id===n.id)&&(ARCH||S.some(s=>s.segs.some(g=>g.n===n.id))));
 N=c.nodes.map(x=>Object.assign(mkNode(x),old[x.id]?{lvl:old[x.id].lvl,glow:old[x.id].glow}:{})).concat(keep);
 E=c.edges.map(e=>({a:e.a,b:e.b,h:0,g:null})).concat(keep.map(n=>({a:'q.exec',b:n.id,h:0,g:null})));
 {const w=N.find(n=>n.id==='b.wrcv');if(w)w.hide=!(LIVE&&HEALTH&&HEALTH.in_recovery)}addUser();renumber();reindex();sparks.length=0;layout();rebuildHist();detect();pane()}
function renumber(){const k={};N.forEach(n=>{if(n.hide){n.row=-1;return}k[n.r]=(k[n.r]||0);n.row=k[n.r]++})}
function ensureAuto(id){if(!id||!id.startsWith('auto.'))return false;const rest=id.slice(5),d=rest.indexOf('.');if(d<1)return false;const t=rest.slice(0,d),e=rest.slice(d+1);
 N.push(mkNode({id,region:AUTO_R[t]||'q',row:0,label:`${t}:${e}`,short:e,kind:'auto',sources:[`${t}:${e}`],events:[],coverage:'sampled',coverage_note:L('web.t_3'),desc:'',auto:true}));
 E.push({a:'q.exec',b:id,h:0,g:null});renumber();reindex();sparks.length=0;relayout=true;return true}


let ws=null;const wsSend=m=>{if(ws&&ws.readyState===1)ws.send(JSON.stringify(m))};
let noteT=0;function note(msg,level){const n=$('note');n.textContent=msg;n.className='note on'+(level==='error'?' error':'');clearTimeout(noteT);noteT=setTimeout(()=>n.className='note',6000)}
function hello(m){LIVE=m.mode==='live';if(LIVE&&HOST&&!HOST.ts_ms){HOST=null;HOSTS=[];hostBar()}if(m.db_now_ms>0)skew=Date.now()-m.db_now_ms;if(m.history_secs>0&&m.history_secs!==HS){HS=m.history_secs;rebuildHist()}EDITION=m.edition;VCPU=m.cores||VCPU;editionUi();instChips();
 editionBadge();$('demoB').classList.toggle('hidden',LIVE);$('tabP').classList.toggle('hidden',m.edition!=='pro');
 ROLE=m.role;LOGIN=!!m.login;if(m.login){$('userB').textContent=`${m.user} · ${m.role==='admin'?L('web.rows_10'):L('web.rows_9')}`;$('userB').classList.remove('hidden');$('um').classList.remove('hidden');$('umAv').textContent=(String(m.user)[0]||'?').toUpperCase();$('logout').classList.remove('hidden')}
 instText(m.instance,m.pg_version,m.cores);if(SCREEN==='g'&&!SRV)loadSrv();
 if(!LIVE&&!S.length){demoInit();extend(now+2);rebuildHist();detect();sync()}
 if(LIVE){S=[];byPid.clear();RH.length=0;rebuildHist();sync()}}
const instText=(i,v,c)=>$('inst').textContent=`${i} · PG ${v} · ${L('web.cpus',{n:c})}`;
function connect(){const proto=location.protocol==='https:'?'wss':'ws';const inst=new URLSearchParams(location.search).get('instance');ws=new WebSocket(`${proto}://${location.host}/ws${inst?'?instance='+encodeURIComponent(inst):''}`);
 ws.onopen=()=>{wsUp=true;wsSend({type:'set_window',seconds:10});if(SCREEN==='g'&&!SET)wsSend({type:'get_settings'})};
 ws.onmessage=e=>{const m=JSON.parse(e.data);
  if(m.type==='hello')hello(m);
  else if(m.type==='catalog'){applyCatalog(m.catalog)}
  else if(m.type==='node_flow'){FLOW=m.flow}
  else if(m.type==='incidents'){SINC=m.incidents;detect();tlDirty=true}
  else if(m.type==='incident_update'){if(!ARCH){const k=SINC.findIndex(x=>x.id===m.incident.id);if(k>=0)SINC[k]=m.incident;else SINC.unshift(m.incident);detect();tlDirty=true}}
  else if(m.type==='session_path'){PATH=m}
  else if(m.type==='topology'){const c=m.graph.caps;VCPU=c.vcpu_cores;instText(c.instance_name,c.pg_version,c.vcpu_cores)}
  else if(m.type==='sessions_range'){if(typeof enterArchive==='function')enterArchive(m)}
  else if(m.type==='settings'){SET=m;if(SCREEN==='g'){const fa=document.activeElement;if(fa)fa.blur();pane();resetInputs($('page'))}}
  else if(m.type==='sessions_history'){if(ARCH)return;// the clock comes from hello: history can end long ago when nobody watched
   if(skew===null)for(const f of m.frames){const d=Date.now()-f.ts_ms;skew=skew===null?d:Math.min(skew,d)}m.frames.forEach(feed);rebuildHist();detect();sync();
}
  else if(m.type==='sessions'){if(ARCH)return;const d=Date.now()-m.frame.ts_ms;skew=skew===null?d:Math.min(skew,d);feed(m.frame)}
  else if(m.type==='tick_update'){V=m.verdict;dataAge=m.data_age_ms;if(m.verdict)VCPU=m.verdict.cpu_cores}
  else if(m.type==='range_result'){RG=m;pane()}
  else if(m.type==='host'){hostIn(m.host)}
  else if(m.type==='health'){HEALTH=m.health;healthTab();replIn(m.health);if(SCREEN==='h')pane()}
  else if(m.type==='verdict_at'){vaPend=0;VA=m;finding()}
  else if(m.type==='notice'){if(archWait&&m.level==='error'){archWait=false;pane()}if(m.message===L('main.connection_notice_2'))pgDown=true;else if(m.message===L('main.connection_notice'))pgDown=false;note(m.message,m.level)}};
 ws.onclose=async()=>{wsUp=false;if(ARCH)return;const r=await fetch('/api/me').catch(()=>null);if(r&&r.status===401){location.href='/login.html';return}setTimeout(connect,1500)}}
/* from the session view: show `at` (db ms) on the engine map with `pid` selected — from the kept
   history in memory when it is in it, else from the stored history */
function toMap(at,pid){const t=tOf(at);
 if(!ARCH&&t>=now-HS&&t<=now){playing=false;LOOP=null;seek(t,true);setMode('rep');if(pid&&S.some(x=>x.pid===pid)){sel=pid;tab='s';toDash()}slow();pane();return}
 if(!PRO()||typeof enterArchive!=='function'){note(L('web.sv_map_old'),'error');return}
 JUMP={at,pid,sent:1};archWait=true;pane();wsSend({type:'query_sessions',start_ms:at-120e3,end_ms:at+60e3})}
/* screen layout: dividers dragged to resize the panel, the status area, the timeline and the session
   view's parts. Kept per account on the server (GET/PUT /api/layout), cached here for the first paint.
   Double-click a divider: its default size. */
const LDEF={pw:360,fh:148,tlh:52,svl:null,svt:150};let LAY={},laySaveT=0;
const LLIM={pw:[260,()=>innerWidth*.6],fh:[90,()=>innerHeight*.5],tlh:[28,()=>260],svl:[260,()=>innerWidth*.7],svt:[60,()=>innerHeight*.55]};
try{LAY=JSON.parse(localStorage.getItem('xray.layout')||'{}')||{}}catch(e){LAY={}}
function layApply(){const st=document.documentElement.style;for(const k in LDEF){const v=LAY[k];if(v==null)st.removeProperty('--'+k);else st.setProperty('--'+k,Math.round(v)+'px')}
 relayout=true;layPos();if(typeof SV!=='undefined'&&SV.open&&typeof svDraw==='function'){svDraw();svDrawTrack()}}
function laySave(){try{localStorage.setItem('xray.layout',JSON.stringify(LAY))}catch(e){}clearTimeout(laySaveT);laySaveT=setTimeout(()=>fetch('/api/layout',{method:'PUT',headers:{'content-type':'application/json'},body:JSON.stringify(LAY)}).catch(()=>{}),500)}
function layLoad(){fetch('/api/layout').then(r=>r.ok?r.json():null).then(j=>{if(!j||typeof j!=='object')return;LAY=j;try{localStorage.setItem('xray.layout',JSON.stringify(LAY))}catch(e){}layApply()}).catch(()=>{})}
function layReset(){LAY={};layApply();laySave()}
const LCUR={pw:()=>$('insp').offsetWidth,fh:()=>$('find').offsetHeight,tlh:()=>$('tlBox').offsetHeight,svl:()=>{const e=document.querySelector('.svlist');return e?e.offsetWidth:400},svt:()=>{const e=$('svTl');return e?e.offsetHeight:150}};
/* how a drag moves each size: +1 grows with the pointer, -1 against it */
const LDIR={pw:['x',-1],fh:['y',1],tlh:['y',-1],svl:['x',1],svt:['y',1]};
function layHandles(){const put=(host,k,cls)=>{if(!host||host.querySelector(`:scope>.rsz[data-k="${k}"]`))return;const h=document.createElement('div');h.className='rsz '+cls;h.dataset.k=k;h.title=L('web.lay_drag');host.appendChild(h)};
 put($('insp'),'pw','v l');put($('wrap'),'fh','h t');put($('tr2'),'tlh','h t');put($('svMain'),'svl','v m');put($('svTlBox'),'svt','h b');layPos()}
/* the session list's divider sits in the gap after the list */
function layPos(){const m=$('svMain'),h=m&&m.querySelector(':scope>.rsz[data-k="svl"]'),l=m&&m.querySelector('.svlist');if(h&&l)h.style.left=(l.offsetLeft+l.offsetWidth+2)+'px'}
{let drag=null;
 document.addEventListener('pointerdown',e=>{const h=e.target.closest('.rsz');if(!h||e.button!==0)return;const k=h.dataset.k;e.preventDefault();h.setPointerCapture(e.pointerId);h.classList.add('on');drag={h,k,x:e.clientX,y:e.clientY,v:LCUR[k]()}});
 document.addEventListener('pointermove',e=>{if(!drag)return;const [ax,sg]=LDIR[drag.k],d=(ax==='x'?e.clientX-drag.x:e.clientY-drag.y)*sg,[lo,hi]=LLIM[drag.k];LAY[drag.k]=Math.max(lo,Math.min(hi(),drag.v+d));layApply()});
 const end=()=>{if(!drag)return;drag.h.classList.remove('on');drag=null;laySave()};
 document.addEventListener('pointerup',end);document.addEventListener('pointercancel',end);
 document.addEventListener('dblclick',e=>{const h=e.target.closest('.rsz');if(!h)return;delete LAY[h.dataset.k];layApply();laySave()});
 addEventListener('resize',layPos)}
layHandles();layApply();
/* status card: text cut off → a click grows the card over the map until the pointer leaves */
{const f=$('find');let tm=0;const shut=()=>{f.classList.remove('xp');clearTimeout(tm)};
 f.addEventListener('click',e=>{const st=e.target.closest('.st');if(!st)return;if(f.classList.contains('xp')){shut();return}
  const h=st.querySelector('h1'),w=st.querySelector('.why');if(!(h&&h.scrollWidth>h.clientWidth+1)&&!(w&&w.scrollHeight>w.clientHeight+1))return;
  f.classList.add('xp');clearTimeout(tm);tm=setTimeout(shut,10000)});
 f.addEventListener('mouseleave',shut)}
$('logout').onclick=async()=>{await fetch('/api/logout',{method:'POST'}).catch(()=>null);location.href='/login.html'};
/* opened as a file (website demo): run the simulator without a server */
if(location.protocol==='file:')hello({mode:'demo',edition:'',user:'',role:'viewer',login:false,instance:'demo-db',pg_version:'18.1',cores:8,history_secs:300});
else if(VIEW_ALL)ovStart();
else{connect();svInit({$,esc,curInst,layout:()=>{layout();slow()},at:()=>msOf(Math.min(T,now)),toMap});layLoad();loadBoard();loadCrit();loadInsts();setInterval(loadInsts,5000);
 // /?settings=n (from the overview's server management): open that settings page
 const sp=new URLSearchParams(location.search).get('settings'),g0=new URLSearchParams(location.search).get('go');if(sp){GS=sp;go('g')}else if(g0&&PAGES[g0])go(g0)}
rebuildHist();detect();
layout();slow();requestAnimationFrame(frame);
/*@addon*/ // an addon's part of the web UI is put here when app.js is served (inside this block)
}

// Idle logout: no key, mouse or touch in any tab of this server for the set minutes ends the
// login (the server ends it too once no page is open). 0 turns it off.
(()=>{const M=+window.IDLE_MIN||0;if(!M)return;const K='xray.act.'+location.port;let last=Date.now(),bye=false;
 const mark=()=>{const n=Date.now();if(n-last<5000)return;last=n;try{localStorage.setItem(K,String(n))}catch(e){}};
 try{localStorage.setItem(K,String(last))}catch(e){}
 ['pointerdown','pointermove','keydown','wheel','touchstart'].forEach(t=>addEventListener(t,mark,{passive:true,capture:true}));
 setInterval(()=>{if(bye)return;let t=last;try{t=Math.max(t,+localStorage.getItem(K)||0)}catch(e){}
  if(Date.now()-t>M*60e3){bye=true;fetch('/api/logout',{method:'POST'}).finally(()=>{location.href='/login.html?idle=1'})}},15000)})();
