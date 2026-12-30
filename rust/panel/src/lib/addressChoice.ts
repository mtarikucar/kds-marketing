import { useCallback } from 'react';
import { useSearchParams } from 'react-router-dom';

/**
 * A list's filter kept in the address (`?show=closed`), so a reload, the back button and a sent
 * link all land on the same list. The first choice is the page's own and is not written; a value
 * the page does not know reads as the first choice.
 */
export function useAddressChoice<T extends string>(key: string, choices: readonly [T, ...T[]]): [T, (value: T) => void] {
  const [params, setParams] = useSearchParams();
  const asked = params.get(key);
  const value = choices.find((c) => c === asked) ?? choices[0];
  const own = choices[0];
  const set = useCallback((next: T) => {
    setParams((prev) => {
      const out = new URLSearchParams(prev);
      if (next === own) out.delete(key);
      else out.set(key, next);
      return out;
    }, { replace: true });
  }, [key, own, setParams]);
  return [value, set];
}
