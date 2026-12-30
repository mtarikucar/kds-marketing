/**
 * After a form is sent and refused on the spot, the person stands in the first field that has to
 * change. One listener serves every form: a field that is wrong says so with `aria-invalid`.
 */
export function goToFirstInvalid(root: Document = document): () => void {
  const onSubmit = (event: Event) => {
    const form = event.target;
    if (!(form instanceof HTMLFormElement)) return;
    // The form marks its fields as it draws again, after this event.
    window.setTimeout(() => form.querySelector<HTMLElement>('[aria-invalid="true"]')?.focus(), 0);
  };
  root.addEventListener('submit', onSubmit);
  return () => root.removeEventListener('submit', onSubmit);
}
