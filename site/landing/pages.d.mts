/** Every page and file, by the name it has in the panel's build. */
export function render(notes: readonly { date: string; version: string; title: string; body: string }[]): Record<string, string>;
