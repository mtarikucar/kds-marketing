/** What rings first, as the server takes it: the digits of an extension or of the caller's own phone. */
export const repLine = (typed: string): string => typed.replace(/\D/g, '');
