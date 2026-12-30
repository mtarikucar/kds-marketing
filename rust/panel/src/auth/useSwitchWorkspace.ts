import { useMutation, useQueryClient } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { switchWorkspace } from '@/api/auth';
import { toast } from '@/components/ui';
import { errorMessage } from '@/lib/errors';
import { SESSION_KEY } from './useSession';

/** Moves this tab to another workspace of the person's; `then` runs once it is there. */
export function useSwitchWorkspace(then?: () => void) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: switchWorkspace,
    onSuccess: async (next) => {
      queryClient.setQueryData(SESSION_KEY, next);
      then?.();
      // An undo still on screen would act in the workspace now open.
      toast.dismiss();
      // Everything else belonged to the previous workspace.
      await queryClient.invalidateQueries({ predicate: (q) => q.queryKey[0] !== SESSION_KEY[0] });
      toast.success(t('shell.switched'));
    },
    onError: (err) => toast.error(errorMessage(t, err)),
  });
}
