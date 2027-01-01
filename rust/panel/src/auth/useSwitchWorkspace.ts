import { useMutation, useQueryClient } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { standIn, switchWorkspace } from '@/api/auth';
import type { MeOut } from '@/api/types';
import { toast } from '@/components/ui';
import { errorMessage } from '@/lib/errors';
import { SESSION_KEY } from './useSession';

/** Moves this tab to another workspace of the person's; `then` runs once it is there. */
export function useSwitchWorkspace(then?: () => void) {
  const { t } = useTranslation();
  return useMove(switchWorkspace, () => { then?.(); return t('shell.switched'); });
}

/** Moves this tab into a copy of a module, or back to the business; a new tab opens in the business. */
export function useStandIn(then: () => void) {
  return useMove(standIn, then);
}

function useMove(move: (workspaceId: string) => Promise<MeOut>, then: () => string | void) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: move,
    onSuccess: async (next) => {
      queryClient.setQueryData(SESSION_KEY, next);
      const said = then();
      // An undo still on screen would act in the workspace now open.
      toast.dismiss();
      // Everything else belonged to the previous workspace.
      await queryClient.invalidateQueries({ predicate: (q) => q.queryKey[0] !== SESSION_KEY[0] });
      if (said) toast.success(said);
    },
    onError: (err) => toast.error(errorMessage(t, err)),
  });
}
