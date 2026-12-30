import { useInfiniteQuery } from '@tanstack/react-query';
import { materialsList, type MaterialsFilter } from '@/api/materials';
import { useMaterialsKey } from './MaterialsShared';

/** The library's files that fit `filter`, a page at a time; while new words are looked for, the last ones stay. */
export function useMaterials(filter: MaterialsFilter, enabled = true) {
  const { q, ...place } = filter;
  const pages = useInfiniteQuery({
    queryKey: [...useMaterialsKey(), 'list', place, q ?? ''],
    queryFn: ({ pageParam }) => materialsList({ ...filter, after: pageParam }),
    initialPageParam: undefined as string | undefined,
    getNextPageParam: (last) => last.next_after ?? undefined,
    placeholderData: (last, query) => (JSON.stringify(query?.queryKey.at(-2)) === JSON.stringify(place) ? last : undefined),
    enabled,
  });
  return { ...pages, files: pages.data?.pages.flatMap((p) => p.materials) ?? [], total: pages.data?.pages[0].total ?? 0 };
}
