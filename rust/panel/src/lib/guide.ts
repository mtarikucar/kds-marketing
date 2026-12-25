import { useQuery } from '@tanstack/react-query';
import { getGuide, type GuideOut, type ModuleGuide } from '@/api/guide';
import { useSession } from '@/auth/useSession';

export const guideKey = (workspaceId: string | null | undefined) => ['workspace-guide', workspaceId] as const;

/** Every installed module's first steps (without them every module simply opens, so one failed read is not retried); `everyMs` reads again on its own while somebody waits for an agent. */
export function useGuide(everyMs?: number) {
  const workspaceId = useSession().data?.current_workspace;
  return useQuery({ queryKey: guideKey(workspaceId), queryFn: getGuide, enabled: !!workspaceId, retry: false, refetchInterval: everyMs ?? false });
}

export function guideOf(data: GuideOut | undefined, module: string): ModuleGuide | undefined {
  return data?.modules.find((m) => m.module === module);
}

/** Whether the member still has first steps to take in the module. */
export const onTheWay = (guide: ModuleGuide | undefined): guide is ModuleGuide => !!guide && guide.yours && guide.next !== null;
