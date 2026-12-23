// Text for the clipboard. A page inside another one may not be allowed the first way, and an old browser lacks it.

/** Copies what an element says; where nothing is allowed, it is marked, so that the person can. */
export async function copyText(from: HTMLElement): Promise<boolean> {
  try {
    await navigator.clipboard.writeText(from.textContent);
    return true;
  } catch {
    getSelection()?.selectAllChildren(from);
    // Out of use, but it works where the way above is refused.
    // oxlint-disable-next-line typescript/no-deprecated
    const done = document.execCommand('copy');
    if (done) getSelection()?.removeAllRanges();
    return done;
  }
}
