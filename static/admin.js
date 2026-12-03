// Photo upload for the product screen. Plain JavaScript, no build step.
// The server renders every message (data-msg-*), so nothing is hard-coded here.
(() => {
  const box = document.getElementById("photo");
  const input = document.getElementById("photo-input");
  const status = document.getElementById("photo-status");
  if (!box || !input || !status) return;

  const maxBytes = Number(box.dataset.maxMb) * 1024 * 1024;
  const say = (text) => {
    status.textContent = text;
  };

  const showPreview = (url) => {
    let img = document.getElementById("photo-preview");
    if (!img) {
      img = document.createElement("img");
      img.id = "photo-preview";
      img.alt = "";
      img.width = 160;
      img.height = 200;
      const empty = document.getElementById("photo-empty");
      if (empty) empty.replaceWith(img);
      else box.querySelector(".photo-preview").append(img);
    }
    img.src = url;
  };

  input.addEventListener("change", async () => {
    const file = input.files && input.files[0];
    if (!file) return;
    if (file.size > maxBytes) {
      say(box.dataset.msgTooBig);
      input.value = "";
      return;
    }
    say(box.dataset.msgUploading);
    input.disabled = true;
    try {
      const res = await fetch(box.dataset.uploadUrl, {
        method: "POST",
        headers: { "X-CSRF-Token": box.dataset.csrf },
        body: file,
        credentials: "same-origin",
      });
      const data = await res.json().catch(() => null);
      if (res.ok && data && data.ok) {
        showPreview(data.thumb);
        say(box.dataset.msgDone);
      } else if (res.status === 413) {
        say(box.dataset.msgTooBig);
      } else {
        say(box.dataset.msgError);
      }
    } catch (_) {
      say(box.dataset.msgError);
    } finally {
      input.disabled = false;
      input.value = "";
    }
  });
})();
