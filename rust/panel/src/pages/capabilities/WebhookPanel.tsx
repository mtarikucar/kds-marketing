import { useQuery } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { connectorHooks } from '@/api/connectors';
import { CopyField } from '@/components/CopyField';
import { QueryState } from '@/components/QueryState';
import { Callout, Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui';
import { HOOKS_KEY } from './queries';

/**
 * Where the providers deliver this workspace's events, to paste into each provider's dashboard:
 * the workspace's NetGSM callback URL per purpose (each carries the workspace's hook token, so the
 * page shows it only to who may manage capabilities), the platform's Meta webhook, whose verify
 * token is never shown, and, once the platform's TikTok app is configured, its TikTok webhook; once
 * the platform's TikTok Business Messaging app is configured, its own webhook too (the operator
 * registers it through TikTok's webhook API, one for the whole app).
 */
export function WebhookPanel() {
  const { t } = useTranslation();
  // The URLs carry the workspace's hook tokens: never served stale, dropped from the cache as soon
  // as this panel is gone.
  const hooks = useQuery({ queryKey: HOOKS_KEY, queryFn: ({ signal }) => connectorHooks(signal), staleTime: 0, gcTime: 0 });
  return (
    <section aria-labelledby="webhook-addresses-title">
      <Card className="rounded-none border-0 border-t border-border bg-transparent">
        <CardHeader className="px-0 pb-4 pt-6">
          <CardTitle id="webhook-addresses-title">{t('capabilities.hooks.title')}</CardTitle>
          <CardDescription>{t('capabilities.hooks.description')}</CardDescription>
        </CardHeader>
        <CardContent className="flex min-w-0 flex-col gap-5 px-0 pb-0">
          <QueryState query={hooks}>
            {hooks.data && (
              <>
                <div className="flex flex-col gap-2">
                  <h4 className="text-sm font-medium text-foreground">{t('capabilities.hooks.netgsmTitle')}</h4>
                  <p className="text-caption text-muted-foreground">{t('capabilities.hooks.netgsmHelp')}</p>
                  {hooks.data.netgsm.map((hook) => {
                    const label = t(`capabilities.hooks.purposes.${hook.purpose}`);
                    return (
                      <div key={hook.purpose} className="flex flex-col gap-1">
                        <span className="text-caption text-muted-foreground">{label}</span>
                        <CopyField label={label} value={hook.url} />
                      </div>
                    );
                  })}
                </div>
                <div className="flex flex-col gap-2">
                  <h4 className="text-sm font-medium text-foreground">{t('capabilities.hooks.metaTitle')}</h4>
                  {hooks.data.meta ? (
                    <>
                      <CopyField label={t('capabilities.hooks.metaUrl')} value={hooks.data.meta.url} />
                      <p className="text-caption text-muted-foreground">{t('capabilities.hooks.verifyTokenHint')}</p>
                    </>
                  ) : (
                    <Callout tone="info">{t('capabilities.hooks.metaMissing')}</Callout>
                  )}
                </div>
                {hooks.data.tiktok && (
                  <div className="flex flex-col gap-2">
                    <h4 className="text-sm font-medium text-foreground">{t('capabilities.hooks.tiktokTitle')}</h4>
                    <CopyField label={t('capabilities.hooks.tiktokUrl')} value={hooks.data.tiktok.url} />
                    <p className="text-caption text-muted-foreground">
                      {t('capabilities.hooks.tiktokHelp', { events: hooks.data.tiktok.events.join(', ') })}
                    </p>
                  </div>
                )}
                {hooks.data.tiktok_dm && (
                  <div className="flex flex-col gap-2">
                    <h4 className="text-sm font-medium text-foreground">{t('capabilities.hooks.tiktokDmTitle')}</h4>
                    <CopyField label={t('capabilities.hooks.tiktokDmUrl')} value={hooks.data.tiktok_dm.url} />
                    <p className="text-caption text-muted-foreground">
                      {t('capabilities.hooks.tiktokDmHelp', { events: hooks.data.tiktok_dm.events.join(', ') })}
                    </p>
                  </div>
                )}
              </>
            )}
          </QueryState>
        </CardContent>
      </Card>
    </section>
  );
}
