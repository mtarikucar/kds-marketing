/** A Turkish number as people write it (`0850 000 00 01`); any other as it came. */
export function phoneLabel(number: string): string {
  const national = /^(?:\+?90|0)?(\d{3})(\d{3})(\d{2})(\d{2})$/.exec(number.replace(/\s/g, ''));
  return national ? `0${national[1]} ${national[2]} ${national[3]} ${national[4]}` : number;
}
