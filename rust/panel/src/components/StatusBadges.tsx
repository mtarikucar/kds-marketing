import { useTranslation } from 'react-i18next';
import { Badge, type BadgeProps } from '@/components/ui';
import type {
  MembershipStatus,
  WorkspaceStatus,
} from '@/api/types';

type Tone = NonNullable<BadgeProps['tone']>;

const WORKSPACE_TONE: Record<WorkspaceStatus, Tone> = {
  pending_payment: 'warning',
  active: 'success',
  suspended: 'danger',
};

const MEMBER_TONE: Record<MembershipStatus, Tone> = {
  invited: 'info',
  active: 'success',
  removed: 'neutral',
};




export function WorkspaceStatusBadge({ status }: { status: WorkspaceStatus }) {
  const { t } = useTranslation();
  return (
    <Badge tone={WORKSPACE_TONE[status]} data-status={status}>
      {t(`status.workspace.${status}`)}
    </Badge>
  );
}

export function MemberStatusBadge({ status }: { status: MembershipStatus }) {
  const { t } = useTranslation();
  return <Badge tone={MEMBER_TONE[status]}>{t(`status.member.${status}`)}</Badge>;
}

