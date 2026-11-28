/** Keep keyboard navigation inside a modal and return focus to what opened it. */
export function dialogFocus(element: HTMLElement) {
  const previous = document.activeElement;
  if (!element.contains(previous)) element.focus({ preventScroll: true });

  function keydown(event: KeyboardEvent) {
    if (event.key !== "Tab" || event.defaultPrevented) return;
    const controls = [...element.querySelectorAll<HTMLElement>("button, input, a[href], select, textarea, details > summary:first-of-type, [tabindex]")]
      .filter((control) =>
        !control.matches(":disabled, [tabindex^='-']") &&
        !control.closest("[inert]") &&
        control.getClientRects().length > 0 &&
        getComputedStyle(control).visibility === "visible",
      );
    if (!controls.length) { event.preventDefault(); element.focus(); return; }
    const index = controls.indexOf(document.activeElement as HTMLElement);
    if (index < 0 || (event.shiftKey && index === 0) || (!event.shiftKey && index === controls.length - 1)) {
      event.preventDefault();
      controls[event.shiftKey ? controls.length - 1 : 0].focus();
    }
  }
  element.addEventListener("keydown", keydown);
  return () => {
    element.removeEventListener("keydown", keydown);
    const current = document.activeElement;
    if (
      previous instanceof HTMLElement &&
      previous.isConnected &&
      (current === document.body || element.contains(current))
    ) {
      previous.focus({ preventScroll: true });
    }
  };
}
