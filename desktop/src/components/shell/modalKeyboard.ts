/** Confine keyboard navigation without consuming input-method composition. */
export function handleModalKeydown(
  e: KeyboardEvent,
  dialog: HTMLElement | null,
  onDismiss: () => void,
): void {
  if (!dialog || e.isComposing || e.keyCode === 229) return;
  if (e.key === 'Escape') {
    e.preventDefault();
    e.stopPropagation();
    onDismiss();
    return;
  }
  if (e.key !== 'Tab' || e.ctrlKey || e.metaKey || e.altKey) return;
  const controls = Array.from(dialog.querySelectorAll<HTMLElement>(
    'button, input:not([type="hidden"]), select, textarea, a[href], audio[controls], [tabindex], [contenteditable="true"]',
  )).filter(el => el.tabIndex >= 0 && !el.matches(':disabled') &&
    !el.closest('[hidden], [inert]') && el.getClientRects().length > 0 &&
    getComputedStyle(el).visibility !== 'hidden');
  const first = controls[0];
  const last = controls[controls.length - 1];
  const active = document.activeElement;
  const outsideSequence = !active || !controls.includes(active as HTMLElement);
  if (!first || outsideSequence || (e.shiftKey ? active === first : active === last)) {
    e.preventDefault();
    e.stopPropagation();
    ((e.shiftKey ? last : first) ?? dialog).focus();
  }
}
