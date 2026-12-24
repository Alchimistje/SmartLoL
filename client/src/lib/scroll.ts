/** The page scrolls in `main` (App.svelte); champ select has its own scrolling columns. */
const page = () => document.querySelector("main");

export const scrollPos = () => page()?.scrollTop ?? 0;

export function scrollPage(top: number) {
  page()?.scrollTo({ top });
}
