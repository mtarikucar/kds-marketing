import { keepPreviousData, useInfiniteQuery } from '@tanstack/react-query';
import { materialsList, type MaterialsFilter } from '@/api/materials';
import { useMaterialsKey } from './MaterialsShared';

/** The library's files that fit `filter`, a page at a time; the last ones stay while the next filter is read. */
export function useMaterials(filter: MaterialsFilter, enabled = true) {
  const pages = useInfiniteQuery({
    queryKey: [...useMaterialsKey(), 'list', filter],
    queryFn: ({ pageParam }) => materialsList({ ...filter, after: pageParam }),
    initialPageParam: undefined as string | undefined,
    getNextPageParam: (last) => last.next_after ?? undefined,
    placeholderData: keepPreviousData,
    enabled,
  });
  return { ...pages, files: pages.data?.pages.flatMap((p) => p.materials) ?? [], total: pages.data?.pages[0].total ?? 0 };
}
