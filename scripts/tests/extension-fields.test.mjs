// Which fields of a page MYLE takes for a sign-in, a new password or a plain address, in more than one language: fields.js, run on stand-in fields.
import assert from "node:assert/strict";
import test from "node:test";
import vm from "node:vm";
import { read } from "./extension-files.mjs";

class HTMLInputElement {}
class Element {}
class ShadowRoot {}

/** A page of forms: each a list of fields ({ type, name, label, … }) with what its buttons and headings say. */
function page(forms, path = "/") {
  const all = [];
  const document = { baseURI: `https://example.com${path}` };
  for (const { fields, says = "" } of forms) {
    const form = Object.assign(new Element(), { fields: [], says });
    form.fields = fields.map((field, at) => Object.assign(new HTMLInputElement(), {
      type: "text", name: "", id: "", autocomplete: "", placeholder: "", title: "", value: "", maxLength: -1, inputMode: "",
      isConnected: true, disabled: false, readOnly: false, form, at, labels: field.label ? [{ textContent: field.label }] : [], ...field,
      getBoundingClientRect: () => ({ width: 300, height: 36, left: 0, top: 40 * at, right: 300, bottom: 40 * at + 36 }),
      checkVisibility: () => true, getRootNode: () => document,
      compareDocumentPosition: (other) => (other.at > at ? 4 : 2),
    }));
    all.push(...form.fields);
  }
  const queryAll = (scope, selector) => {
    if (selector.startsWith("button")) return [{ textContent: scope.says }];
    if (selector === "[formaction]") return [];
    const fields = scope.fields ?? all;
    return selector.includes("password") ? fields.filter((field) => field.type === "password") : fields;
  };
  const my = {
    settings: {}, plain: (text) => text.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase(),
    getAttr: (el, name) => (name === "autocomplete" ? el.autocomplete ?? null : el[name] ?? null), autocompleteOf: (el) => el.autocomplete ?? "",
    queryAll, deepAll: (selector) => queryAll({}, selector), deepActive: () => null, closestDeep: () => null,
  };
  const context = vm.createContext({
    HTMLInputElement, Element, ShadowRoot, document, location: { hostname: "example.com", pathname: path }, Node: { DOCUMENT_POSITION_FOLLOWING: 4 },
    URL, scrollX: 0, scrollY: 0, getComputedStyle: () => ({}),
  });
  Object.defineProperty(context, "__myle", { value: my });
  vm.runInContext("globalThis.__myle = __myle;", context);
  vm.runInContext(read("content/fields.js"), context);
  return { ...my, all };
}
const password = (extra = {}) => ({ type: "password", ...extra });

test("the first step of a sign-in is known in other languages too", () => {
  for (const [label, says] of [
    ["Όνομα χρήστη", "Σύνδεση"], ["Ηλεκτρονικό ταχυδρομείο", "Συνέχεια Σύνδεση"], ["Benutzername", "Weiter"], ["Adresse courriel", "Connexion"],
    ["Correo electrónico", "Iniciar sesión"], ["Nome utente", "Accedi"], ["Kullanıcı adı", "Giriş yap"], ["Логин", "Войти"],
  ]) {
    const { loginKind, all } = page([{ fields: [{ label }], says }]);
    assert.equal(loginKind(all[0]), "step", `${label} · ${says}`);
  }
});
test("a newsletter's or a contact form's address is no sign-in, and a lone one is only maybe", () => {
  const kind = (says, path) => {
    const { loginKind, all } = page([{ fields: [{ type: "email", name: "email" }], says }], path);
    return loginKind(all[0]);
  };
  assert.equal(kind("Subscribe to our newsletter"), null);
  assert.equal(kind("Εγγραφή στο ενημερωτικό δελτίο"), null);
  assert.equal(kind("Contact us Send"), null);
  assert.equal(kind("Send"), "maybe");
  assert.equal(kind("Send", "/login"), "step", "on a sign-in page");
  assert.equal(kind("Next Sign in"), "step");
});
test("a new password never goes into the field for the one in use", () => {
  for (const [current, fresh] of [["Current password", "New password"], ["Τωρινός κωδικός", "Νέος κωδικός"], ["Aktuelles Passwort", "Neues Passwort"], ["Mot de passe actuel", "Nouveau mot de passe"]]) {
    const { newPasswordFields, all } = page([{ fields: [password({ label: current }), password({ label: fresh })], says: "Save" }]);
    assert.equal(newPasswordFields(all[0]).fields.length, 0, current);
    const found = newPasswordFields(all[1]);
    assert.deepEqual([[...found.fields], found.marked], [[all[1]], true], fresh);
  }
  // Nothing says which is which: at least never into the first.
  const { newPasswordFields, all } = page([{ fields: [password({ name: "p1" }), password({ name: "p2" })], says: "Save" }]);
  assert.equal(newPasswordFields(all[0]).fields.length, 0);
  assert.deepEqual([...newPasswordFields(all[1]).fields], [all[1]]);
});
test("a sign-up gets the same new password in both of its fields", () => {
  for (const repeat of ["Confirm password", "Επανάληψη κωδικού", "Passwort wiederholen", "Confirmer le mot de passe"]) {
    const { newPasswordFields, all } = page([{ fields: [{ type: "email" }, password({ label: "Password" }), password({ label: repeat })], says: "Sign up" }]);
    assert.equal(newPasswordFields(all[1]).fields.length, 2, repeat);
  }
  const single = page([{ fields: [{ type: "email" }, password({ label: "Password" })], says: "Create account" }]);
  assert.equal(single.newPasswordFields(single.all[1]).fields.length, 1);
  const signIn = page([{ fields: [{ type: "email" }, password({ label: "Password" })], says: "Sign in" }]);
  assert.equal(signIn.newPasswordFields(signIn.all[1]).fields.length, 0, "a sign-in asks for no new one");
});
test("the user name of a sent form comes from the field beside it, or from the one a two-step sign-in carries along", () => {
  const plainForm = page([{ fields: [{ type: "email", value: " ana@example.com " }, password({ value: "x" })] }]);
  assert.equal(plainForm.usernameSent(plainForm.all[1]), "ana@example.com");
  const second = page([{ fields: [{ type: "hidden", autocomplete: "username", value: "ana@gmail.com" }, password({ value: "x" })] }]);
  assert.equal(second.usernameSent(second.all[1]), "ana@gmail.com");
  const silent = page([{ fields: [{ type: "hidden", name: "csrf", value: "8a7f" }, password({ value: "x" })] }]);
  assert.equal(silent.usernameSent(silent.all[1]), "", "nothing is made up");
});
test("a 2FA code field is told from a postal code, a card's code or a phone number", () => {
  const isCode = (field, says = "") => {
    const { isCodeField, all } = page([{ fields: [field], says }]);
    return isCodeField(all[0]);
  };
  assert.ok(isCode({ autocomplete: "one-time-code" }));
  assert.ok(isCode({ label: "Κωδικός επαλήθευσης" }));
  assert.ok(isCode({ label: "Enter the code from your authenticator app" }));
  assert.ok(isCode({ inputMode: "numeric", maxLength: 6 }));
  assert.ok(!isCode({ inputMode: "numeric", maxLength: 6, label: "Ταχυδρομικός κώδικας" }));
  assert.ok(!isCode({ inputMode: "numeric", maxLength: 8, name: "phone" }));
});
test("an account's email beside its user name is known as making an account", () => {
  const { all, isSignUp, isUsernameOnly, loginKind } = page([{ fields: [{ type: "email", name: "email" }, { name: "username" }, password({ autocomplete: "new-password" })], says: "Create account" }]);
  assert.deepEqual([loginKind(all[0]), isUsernameOnly(all[0]), isSignUp(all[0])], [null, true, true], "not the login's name, but a new address goes there");
});
