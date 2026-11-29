import { Component, type ReactNode } from 'react';
import { useTranslation } from 'react-i18next';
import { Button, Callout } from '@/components/ui';

/**
 * Around a page part loaded on demand (`lazy`): a tab opened before a deploy asks for a chunk the
 * new build no longer has, its import fails, and without this the whole app would unmount to a
 * blank page. Instead the part says there is a new version and offers a reload; the rest of the
 * page stays.
 */
export class ChunkBoundary extends Component<{ children: ReactNode }, { failed: boolean }> {
  state = { failed: false };

  static getDerivedStateFromError() {
    return { failed: true };
  }

  render() {
    return this.state.failed ? <ReloadNotice /> : this.props.children;
  }
}

function ReloadNotice() {
  const { t } = useTranslation();
  return (
    <Callout tone="info">
      <p role="status">{t('postsStudio.reload.line')}</p>
      <Button className="mt-2" size="sm" onClick={() => window.location.reload()}>{t('postsStudio.reload.button')}</Button>
    </Callout>
  );
}
