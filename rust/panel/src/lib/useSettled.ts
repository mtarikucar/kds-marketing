import { useEffect, useState } from 'react';

/** A value that settles `ms` after its last change (a question asked once typing stops). */
export function useSettled<T>(value: T, ms = 400): T {
  const [settled, setSettled] = useState(value);
  const text = JSON.stringify(value);
  useEffect(() => {
    const id = setTimeout(() => setSettled(value), ms);
    return () => clearTimeout(id);
    // The text stands for the value: a new object with the same content changes nothing.
  }, [text, ms]);
  return settled;
}
