// Same colour theme as the app (chosen there, kept in this browser).
try{const t=localStorage.getItem('xray.theme');if(['graphite','mocha','peri','cloud'].includes(t))document.documentElement.setAttribute('data-theme',t)}catch(e){}
const $ = (id) => document.getElementById(id);
async function post(url, body, errEl) {
  errEl.textContent = "";
  try {
    const r = await fetch(url, { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify(body) });
    if (r.ok) { location.href = "/"; return; }
    const j = await r.json().catch(() => ({}));
    errEl.textContent = j.error || `${L('login.j',{status:r.status})}`;
  } catch {
    errEl.textContent = L('login.j_2');
  }
}
$("login-form").addEventListener("submit", (e) => {
  e.preventDefault();
  post("/api/login", { user: $("user").value, password: $("password").value }, $("login-error"));
});
$("setup-form").addEventListener("submit", (e) => {
  e.preventDefault();
  if ($("spass").value !== $("spass2").value) { $("setup-error").textContent = L('login.j_3'); return; }
  post("/api/setup", { code: $("code").value, user: $("suser").value, password: $("spass").value }, $("setup-error"));
});
// Sent here after the idle time.
if (new URLSearchParams(location.search).get("idle") === "1") $("login-error").textContent = L('login.idle');
// No account yet: show the first-admin form instead.
fetch("/api/setup").then((r) => (r.ok ? r.json() : null)).then((j) => {
  if (j && j.needed) { $("login-form").classList.add("hidden"); $("setup-form").classList.remove("hidden"); $("code").focus(); }
}).catch(() => {});
