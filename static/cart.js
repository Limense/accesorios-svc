// Shopping cart. Plain JavaScript, no build step.
// The cart is a list of {v: variantId, q: quantity} saved in localStorage.
// Names, prices and totals are NEVER kept here: the server renders them
// (/carrito/lineas) and recomputes everything again when the order is placed.
(() => {
  const KEY = "cart";
  const MAX_QTY = 20;

  const load = () => {
    try {
      const raw = JSON.parse(localStorage.getItem(KEY) || "[]");
      return Array.isArray(raw)
        ? raw.filter((x) => x && Number.isInteger(x.v) && Number.isInteger(x.q) && x.v > 0 && x.q > 0)
        : [];
    } catch (_) {
      return [];
    }
  };
  const save = (items) => {
    try {
      localStorage.setItem(KEY, JSON.stringify(items));
    } catch (_) {
      /* private mode or storage full: the cart just will not persist */
    }
    badge();
  };
  const encode = (items) => items.map((i) => `${i.v}.${i.q}`).join(",");

  function badge() {
    const n = load().reduce((sum, i) => sum + i.q, 0);
    document.querySelectorAll("[data-cart-count]").forEach((el) => {
      el.textContent = String(n);
      el.hidden = n === 0;
    });
  }

  // ---- product page: "add to cart" ----
  const buy = document.querySelector("[data-buy]");
  if (buy) {
    const status = buy.querySelector("[data-buy-status]");
    const say = (text) => {
      if (status) status.textContent = text;
    };
    buy.querySelector("[data-add]")?.addEventListener("click", () => {
      const field = buy.querySelector('input[name="variant"]:checked') || buy.querySelector('input[name="variant"]');
      const id = field ? Number(field.value) : 0;
      if (!Number.isInteger(id) || id <= 0) return;
      const items = load();
      const line = items.find((i) => i.v === id);
      if (line && line.q >= MAX_QTY) {
        say(buy.dataset.msgMax);
        return;
      }
      if (line) line.q += 1;
      else items.push({ v: id, q: 1 });
      save(items);
      say(buy.dataset.msgAdded);
    });
  }

  // ---- cart page ----
  const root = document.getElementById("cart-root");
  const form = document.getElementById("checkout");
  if (root) {
    const refresh = async () => {
      const items = load();
      let html;
      try {
        const res = await fetch(`${root.dataset.linesUrl}?i=${encodeURIComponent(encode(items))}`, {
          credentials: "same-origin",
        });
        if (!res.ok) throw new Error(String(res.status));
        html = await res.text();
      } catch (_) {
        root.textContent = root.dataset.msgError;
        return;
      }
      // Same-origin HTML that the server built and escaped.
      root.innerHTML = html;

      // Forget items the shop no longer sells.
      const lines = root.querySelector("[data-valid]");
      const valid = new Set((lines?.dataset.valid || "").split(",").filter(Boolean).map(Number));
      const kept = items.filter((i) => valid.has(i.v));
      if (kept.length !== items.length) save(kept);

      if (form) {
        form.hidden = kept.length === 0;
        const field = form.querySelector("[data-cart-field]");
        if (field) field.value = encode(kept);
      }
    };

    root.addEventListener("click", (event) => {
      const button = event.target.closest("button[data-variant]");
      if (!button) return;
      const id = Number(button.dataset.variant);
      let items = load();
      if (button.hasAttribute("data-remove")) {
        items = items.filter((i) => i.v !== id);
      } else {
        const delta = Number(button.dataset.qty);
        items = items
          .map((i) => (i.v === id ? { v: i.v, q: Math.min(MAX_QTY, i.q + delta) } : i))
          .filter((i) => i.q > 0);
      }
      save(items);
      refresh();
    });

    form?.addEventListener("submit", (event) => {
      const items = load();
      if (items.length === 0) {
        event.preventDefault();
        return;
      }
      const field = form.querySelector("[data-cart-field]");
      if (field) field.value = encode(items);
    });

    refresh();
  }

  // ---- order placed: the cart has become an order ----
  if (document.querySelector("[data-clear-cart]")) save([]);

  window.addEventListener("storage", badge);
  badge();
})();
