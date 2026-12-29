/** Letters as a person means them in a search: `İ`, `I` and `ı` are all `i`, accents count for nothing. */
export const plain = (text: string) =>
  text
    .toLocaleLowerCase('tr')
    .replace(/ı/g, 'i')
    .normalize('NFD')
    .replace(/\p{M}/gu, '');
