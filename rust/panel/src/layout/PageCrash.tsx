import { useTranslation } from 'react-i18next';
import { Link } from 'react-router-dom';
import { AlertCircle } from 'lucide-react';
import { Button, EmptyState } from '@/components/ui';
import { useTabTitle } from '@/lib/tabTitle';

/** What stands in a page's place when it breaks while it is being shown; the menu around it stays. */
export function PageCrash() {
  const { t } = useTranslation();
  useTabTitle(t('pageCrash.title'));
  return (
    <div role="alert" className="flex min-h-[60vh] items-center justify-center p-4">
      <EmptyState
        className="max-w-md bg-surface"
        headingLevel="h1"
        icon={<AlertCircle className="h-8 w-8" />}
        title={t('pageCrash.title')}
        description={t('pageCrash.body')}
        action={
          <div className="flex flex-wrap justify-center gap-2">
            <Button onClick={() => window.location.reload()}>{t('common.retry')}</Button>
            <Button asChild variant="outline"><Link to="/">{t('notFound.home')}</Link></Button>
          </div>
        }
      />
    </div>
  );
}
