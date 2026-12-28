// Which fields of a page MYLE takes for a card's or an address's, in more than one language, and what it writes in them: forms.js, run on stand-in fields. (Filling and the menu were tried in Edge and Firefox themselves.)
import assert from "node:assert/strict";
import test from "node:test";
import vm from "node:vm";
import { pick, read } from "./extension-files.mjs";

class Element {}
class HTMLInputElement extends Element {}
class HTMLSelectElement extends Element {}
class HTMLTextAreaElement extends Element {}

/** A form of `fields` ({ name, label, autocomplete, type, tag }), with fields.js's own reading of them. */
function form(fields, path = "/") {
  const document = { baseURI: "https://shop.example/", addEventListener() {}, documentElement: { lang: "en" } };
  const box = Object.assign(new Element(), { fields: [] });
  const attr = (el, name) => (name === "autocomplete" ? el.autocomplete ?? null : el[name] ?? null);
  box.fields = fields.map((field, at) => Object.assign(new (field.tag === "select" ? HTMLSelectElement : HTMLInputElement)(), {
    type: "text", name: "", id: "", autocomplete: "", placeholder: "", title: "", value: "", maxLength: -1, inputMode: "", isConnected: true, disabled: false, readOnly: false,
    form: box, labels: field.label ? [{ textContent: field.label }] : [], getBoundingClientRect: () => ({ width: 300, height: 36, left: 0, top: 40 * at, right: 300, bottom: 40 * at + 36 }),
    checkVisibility: () => !field.hidden, getRootNode: () => document, compareDocumentPosition: () => 4, ...field,
  }));
  const queryAll = (scope, selector) => (/^(?:button|\[formaction)/.test(selector) ? [] : selector.includes("password") ? box.fields.filter((el) => el.type === "password") :
    box.fields.filter((el) => selector.includes("select") || el instanceof HTMLInputElement));
  const window = {};
  window.top = window;
  const my = {
    ext: { runtime: { id: "test", onMessage: { addListener() {} } } }, settings: { offers: true }, settled: Promise.resolve(), somethingWaits: () => false,
    plain: (text) => text.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase(), getAttr: attr, autocompleteOf: (el) => el.autocomplete, queryAll, deepAll: (selector) => queryAll(null, selector), deepActive: () => null, closestDeep: () => null,
  };
  const context = vm.createContext({
    Element, HTMLInputElement, HTMLSelectElement, HTMLTextAreaElement, ShadowRoot: class {}, document, window, location: { hostname: "shop.example", pathname: path }, Node: { DOCUMENT_POSITION_FOLLOWING: 4 },
    URL, scrollX: 0, scrollY: 0, queueMicrotask, getComputedStyle: () => ({}),
  });
  Object.defineProperty(context, "__myle", { value: my });
  vm.runInContext("globalThis.__myle = __myle;", context);
  for (const file of ["content/fields.js", "content/forms.js"]) vm.runInContext(read(file), context);
  return { ...my, all: box.fields, parts: (field) => { const found = my.formAt(field); return found && [found.kind, ...found.parts.keys()]; } };
}

test("a card's form is known by the browsers' own names, and by what its fields are called", () => {
  const marked = form([{ autocomplete: "cc-name" }, { autocomplete: "cc-number" }, { autocomplete: "cc-exp-month", tag: "select" }, { autocomplete: "cc-exp-year", tag: "select" }, { autocomplete: "billing cc-csc", type: "password" }]);
  assert.deepEqual(marked.parts(marked.all[1]), ["card", "card.holder", "card.number", "expiry.month", "expiry.year", "card.cvv"]);
  for (const [number, expiry, code] of [
    ["Card number", "Expiry date (MM/YY)", "Security code"], ["Αριθμός κάρτας", "Ημερομηνία λήξης", "CVV"], ["Kartennummer", "Gültig bis", "Prüfnummer"],
    ["Numéro de carte", "Date d'expiration", "Cryptogramme"], ["Número de tarjeta", "Fecha de caducidad", "CVC"], ["Номер карты", "Срок действия", "CVC"],
  ]) {
    const page = form([{ label: number }, { label: expiry }, { label: code }]);
    assert.deepEqual(page.parts(page.all[0]), ["card", "card.number", "card.expiry", "card.cvv"], number);
  }
  const named = form([{ name: "cardNumber" }, { name: "cc_exp_month" }, { name: "cc_exp_year" }, { name: "cardholderName" }]);
  assert.deepEqual(named.parts(named.all[0]), ["card", "card.number", "expiry.month", "expiry.year", "card.holder"]);
  const alone = form([{ autocomplete: "cc-csc" }]);
  assert.deepEqual(alone.parts(alone.all[0]), ["card", "card.cvv"], "a payment company's frame has one field");
});
test("what only looks like a card's field is left alone", () => {
  const lone = form([{ label: "Card number" }, { label: "Store" }]);
  assert.equal(lone.parts(lone.all[0]), null, "a loyalty card asks for no date");
  const gift = form([{ label: "Card number" }, { label: "Expiry" }, { label: "Gift card number" }, { label: "Gift card code" }, { label: "Expiry", hidden: true, name: "trap" }]);
  assert.deepEqual(gift.parts(gift.all[0]), ["card", "card.number", "card.expiry"]);
  assert.equal(gift.parts(gift.all[2]), null);
  assert.equal(gift.parts(gift.all[4]), null, "one out of sight is never filled");
});
test("a card's hidden code is no password, and no 2FA code", () => {
  const pay = form([{ label: "Card number" }, { label: "Expiry" }, { label: "CVV", type: "password", maxLength: 3 }, { label: "Security code", name: "cvc", inputMode: "numeric", maxLength: 6 }]);
  assert.equal(pay.loginKind(pay.all[2]), null);
  assert.equal(pay.isCodeField(pay.all[3]), false);
  const code = form([{ label: "Security code", inputMode: "numeric", maxLength: 6 }]);
  assert.equal(code.isCodeField(code.all[0]), true, "on its own it still is one");
});
test("an address's form has a street, a city or a postcode, not just a name and an email", () => {
  for (const labels of [
    ["First name", "Last name", "Street address", "City", "ZIP code", "Country"], ["Όνομα", "Επώνυμο", "Διεύθυνση", "Πόλη", "Ταχυδρομικός κώδικας", "Χώρα"],
    ["Vorname", "Nachname", "Straße und Hausnummer", "Ort", "PLZ", "Land"], ["Prénom", "Nom de famille", "Adresse", "Ville", "Code postal", "Pays"],
  ]) {
    const page = form(labels.map((label) => ({ label })));
    assert.deepEqual(page.parts(page.all[2]), ["identity", "identity.firstName", "identity.lastName", "identity.street", "identity.city", "identity.postcode", "identity.country"], labels[0]);
  }
  const written = form([{ name: "billing[address_1]" }, { name: "billingCity" }, { name: "billing_postcode" }, { name: "billing_phone", type: "tel" }, { name: "billing_email", type: "email" }, { name: "address_2" }]);
  assert.deepEqual(written.parts(written.all[0]), ["identity", "identity.street", "identity.city", "identity.postcode", "identity.phone", "identity.email"]);
  const contact = form([{ label: "Name" }, { label: "Email", type: "email" }, { label: "Message" }]);
  assert.equal(contact.parts(contact.all[0]), null);
  // An account made along with an address: its email goes with the password.
  const account = form([{ label: "Email", type: "email" }, { type: "password", label: "Password" }, { label: "Street address" }, { label: "City" }]);
  assert.equal(account.parts(account.all[0]), null);
  assert.equal(account.parts(account.all[2])[0], "identity");
});
test("the popup hears which of the vault's own fields a frame has", () => {
  const page = form([{ autocomplete: "cc-number" }, { autocomplete: "cc-exp-month", tag: "select" }, { autocomplete: "cc-exp-year", tag: "select" }, { autocomplete: "name" }, { autocomplete: "street-address" }, { autocomplete: "postal-code" }]);
  const { card, identity } = page.formsHere();
  assert.deepEqual([[...card], [...identity]], [["card.number", "card.expiry"], ["identity.firstName", "identity.lastName", "identity.street", "identity.postcode"]]);
});
test("a card's date is written the way its field asks", () => {
  const expiryFor = pick("expiryFor", { my: { getAttr: (el, name) => el[name] ?? null }, plain: (text) => text.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase() });
  for (const [field, written] of [
    [{}, "03/31"], [{ placeholder: "MM / YY", maxLength: 7 }, "03/31"], [{ placeholder: "MM/YYYY" }, "03/2031"], [{ placeholder: "ΜΜ/ΕΕΕΕ" }, "03/2031"], [{ placeholder: "MM/JJ" }, "03/31"],
    [{ maxLength: 4 }, "0331"], [{ maxLength: 7 }, "03/2031"], [{ type: "month" }, "2031-03"],
  ]) assert.equal(expiryFor({ type: "text", maxLength: -1, ...field }, "03", "2031"), written, JSON.stringify(field));
});
test("a typed card is read whatever way it was written, and only a real number is one", () => {
  const expiryIn = pick("expiryIn");
  const read = (values) => expiryIn(new Map(Object.entries(values).map(([part, value]) => [part, [{ value }]])));
  for (const typed of ["03/31", "3/2031", "03 / 31", "0331", "2031-03", "03-2031"]) assert.equal(read({ "card.expiry": typed }), "03/2031", typed);
  assert.equal(read({ "expiry.month": "3", "expiry.year": "2031" }), "03/2031");
  assert.equal(read({ "expiry.month": "03 - March", "expiry.year": "31" }), "03/2031");
  for (const typed of ["", "13/31", "soon"]) assert.equal(read({ "card.expiry": typed }), "", typed);
  const realNumber = pick("realNumber");
  for (const number of ["4111111111111111", "5555555555554444", "378282246310005"]) assert.ok(realNumber(number), number);
  for (const number of ["4111111111111112", "0000000000000000", "1234", "41111111111111112222"]) assert.ok(!realNumber(number), number);
});
