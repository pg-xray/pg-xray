// Copy buttons on the command blocks. The page works without this file.
(function () {
  var ui = window.PGX_UI || { copy: "Copy", copied: "Copied" };
  if (!navigator.clipboard) return;
  document.querySelectorAll("pre.code").forEach(function (pre) {
    var code = pre.querySelector("code");
    if (!code) return;
    var btn = document.createElement("button");
    btn.type = "button";
    btn.className = "copy";
    btn.textContent = ui.copy;
    btn.addEventListener("click", function () {
      navigator.clipboard.writeText(code.textContent.trim() + "\n").then(function () {
        btn.textContent = ui.copied;
        setTimeout(function () { btn.textContent = ui.copy; }, 1600);
      });
    });
    pre.classList.add("has-copy");
    pre.appendChild(btn);
  });
})();
