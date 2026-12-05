import { expect, test, type Page } from "@playwright/test";

// The tests share one shop and run in order: each one leaves it ready for the next.

async function placeOrder(page: Page, name: string): Promise<string> {
  await page.goto("/producto/aros-perla");
  await page.getByRole("button", { name: "Agregar al carrito" }).click();
  await expect(page.getByText("Agregado al carrito.")).toBeVisible();
  await page.goto("/carrito");
  await expect(page.getByText("Aros perla")).toBeVisible();
  await page.getByLabel("Nombre").fill(name);
  await page.getByLabel("Celular (WhatsApp)").fill("987654321");
  await page.getByRole("button", { name: "Hacer pedido" }).click();
  await expect(page.getByRole("heading", { name: "¡Recibimos tu pedido!" })).toBeVisible();
  const code = (await page.locator(".placed-code").innerText()).trim();
  expect(code).toMatch(/^[A-Z2-9]{6}$/);
  return code;
}

async function signIn(page: Page) {
  await page.goto("/admin/login");
  await page.getByLabel("Usuario").fill("carla");
  await page.getByLabel("Contraseña").fill("correct-password-1");
  await page.getByRole("button", { name: "Entrar" }).click();
  await expect(page).toHaveURL(/\/admin\/pedidos$/);
}

async function openOrder(page: Page, code: string) {
  await page.goto("/admin/pedidos");
  await page.getByRole("link", { name: code }).click();
  await expect(page.getByRole("heading", { name: new RegExp(code) })).toBeVisible();
}

let firstCode = "";

test("the public pages load without a session", async ({ page }) => {
  await page.goto("/");
  await expect(page.locator("header")).toBeVisible();
  await page.goto("/tienda");
  await expect(page.getByText("Aros perla")).toBeVisible();
});

test("the panel is closed to visitors", async ({ page }) => {
  await page.goto("/admin/pedidos");
  await expect(page).toHaveURL(/\/admin\/login$/);
});

test("a wrong password is refused", async ({ page }) => {
  await page.goto("/admin/login");
  await page.getByLabel("Usuario").fill("carla");
  await page.getByLabel("Contraseña").fill("not-the-password");
  await page.getByRole("button", { name: "Entrar" }).click();
  await expect(page.getByText("Usuario o contraseña incorrectos.")).toBeVisible();
});

test("a shopper places an order and gets the WhatsApp link", async ({ page }) => {
  firstCode = await placeOrder(page, "Ana Prueba");
  const link = page.getByRole("link", { name: "Enviar por WhatsApp" });
  await expect(link).toHaveAttribute("href", /^https:\/\/wa\.me\/\d+\?text=/);
  // The cart is emptied once the order is in.
  await page.goto("/carrito");
  await expect(page.getByText("Tu carrito está vacío.")).toBeVisible();
});

test("the owner confirms, collects, delivers: stock goes down once", async ({ page }) => {
  await signIn(page);
  await openOrder(page, firstCode);
  await expect(page.getByText("Pendiente").first()).toBeVisible();

  await page.getByRole("button", { name: "Confirmar pedido" }).click();
  await expect(page.getByText("Pedido confirmado. El stock ya se descontó.")).toBeVisible();
  await expect(page.getByText("Sin pagar").first()).toBeVisible();

  await page.getByRole("button", { name: "Marcar como pagado (Yape)" }).click();
  await expect(page.getByText("Pago registrado.")).toBeVisible();
  await expect(page.getByText("S/ 10.00 por Yape")).toBeVisible();
  await expect(page.getByRole("button", { name: "Marcar como pagado (Yape)" })).toHaveCount(0);

  await page.getByRole("button", { name: "Marcar como entregado" }).click();
  await expect(page.getByText("Pedido marcado como entregado.")).toBeVisible();
  await expect(page.getByRole("button", { name: "Anular pedido" })).toHaveCount(0);

  // Aros perla started with 3 units: one was sold.
  await page.goto("/producto/aros-perla");
  await expect(page.getByText("Quedan 2 disponibles")).toBeVisible();
});

test("the list can be filtered", async ({ page }) => {
  await signIn(page);
  await page.goto("/admin/pedidos?f=delivered");
  await expect(page.getByRole("link", { name: firstCode })).toBeVisible();
  await page.goto("/admin/pedidos?f=pending");
  await expect(page.getByRole("link", { name: firstCode })).toHaveCount(0);
});

test("cancelling a confirmed order puts the stock back", async ({ page, context }) => {
  const code = await placeOrder(page, "Beto Prueba");
  await context.clearCookies();
  await signIn(page);
  await openOrder(page, code);
  await page.getByRole("button", { name: "Confirmar pedido" }).click();
  await expect(page.getByText("Pedido confirmado. El stock ya se descontó.")).toBeVisible();

  await page.goto("/producto/aros-perla");
  await expect(page.getByText("Quedan 1 disponibles")).toBeVisible();

  await openOrder(page, code);
  await page.getByRole("button", { name: "Anular pedido" }).click();
  await expect(page.getByText("Pedido anulado. El stock se devolvió.")).toBeVisible();

  await page.goto("/producto/aros-perla");
  await expect(page.getByText("Quedan 2 disponibles")).toBeVisible();
});

test("a customer's name cannot inject markup into the panel", async ({ page, context }) => {
  const code = await placeOrder(page, "<img src=x onerror=window.__pwned=1>");
  await context.clearCookies();
  await signIn(page);
  await openOrder(page, code);
  await expect(page.getByText("<img src=x onerror=window.__pwned=1>")).toBeVisible();
  expect(await page.evaluate(() => (window as any).__pwned)).toBeUndefined();
});
