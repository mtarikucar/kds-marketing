import { useState } from 'react';
import { useMutation, useQueryClient } from '@tanstack/react-query';
import { CheckCircle2, Disc, ExternalLink, Hash, PhoneIncoming, PhoneOutgoing, Smartphone, type LucideIcon } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { LINE_GIVES, OWN_PHONE, setCallLine, type LineGives, type LineOut, type LineRecipe } from '@/api/callLine';
import { stops } from '@/api/readiness';
import { ErrorCallout } from '@/components/ErrorCallout';
import { SetupSteps } from '@/components/setup/SetupSteps';
import { WayCard } from '@/components/setup/WayCard';
import { Button } from '@/components/ui';
import { formatMoney } from '@/lib/format';
import { invalidateCapabilities } from '@/pages/capabilities/queries';
import { KindMark } from '@/pages/connect/brands';
import { ConnectKind } from '@/pages/connections/forms';
import { LineApply } from './LineApply';
import { LineForm, LineLights } from './LineLights';
import { LineTest } from './LineTest';
import { LINE_KEY, keepLine, needsLine, ownLine } from './useCallLine';

const GIVES_ICON: Record<LineGives, LucideIcon> = {
  outbound: PhoneOutgoing,
  inbound: PhoneIncoming,
  recording: Disc,
  business_number: Hash,
};

/** What a way costs a month, as its provider lists it. */
function usePrice() {
  const { t, i18n } = useTranslation();
  return ({ price }: LineRecipe): string | undefined => {
    if (!price) return undefined;
    if (price.monthly_minor === 0) return t('calls.line.free');
    const month = t(price.vat_included === false ? 'calls.line.monthlyNoVat' : 'calls.line.monthly', { price: formatMoney(price.monthly_minor, 'TRY', i18n.language) });
    return price.paid_yearly ? t('calls.line.paidYearly', { price: month }) : month;
  };
}

/**
 * From nothing to a phone that rings, for someone who has never set one up: pick a way, connect
 * it, ring your own phone and say that it rang. Each step stands on what the server says of the
 * line, so leaving and coming back lands where the person left.
 */
export function LineSetup({ out, onDone }: { out: LineOut; /** The setup is over; `call` when the person goes straight to a call. */ onDone: (call: boolean) => void }) {
  const { t } = useTranslation();
  const client = useQueryClient();
  const price = usePrice();
  const [skipped, setSkipped] = useState(false);
  const line = ownLine(out);
  const choose = useMutation({
    mutationFn: (kind: string | null) => setCallLine(kind ? { kind } : {}),
    onSuccess: async (next) => {
      keepLine(client, next);
      await invalidateCapabilities(client);
    },
  });
  const steps = (['choose', 'connect', 'ring', 'ready'] as const).map((id) => ({ id, label: t(`calls.line.steps.${id}`) }));
  const recipe = out.recipes.find((r) => r.kind === (line?.kind ?? out.setup?.kind));
  const rang = line?.kind === OWN_PHONE || out.me.tested?.rang === true;
  const step = !line ? (out.setup && recipe ? 1 : 0) : needsLine(out) || line.checks.some(stops) ? 1 : rang || skipped ? 3 : 2;
  const frame = { label: t('calls.line.setup'), steps, current: step };

  if (step === 0) {
    return (
      <SetupSteps {...frame} title={t('calls.line.chooseTitle')}>
        <ErrorCallout error={choose.error} />
        <div className="grid gap-5 md:grid-cols-2">
          {out.recipes.map((way) => {
            const own = way.kind === OWN_PHONE;
            return (
              <WayCard
                key={way.kind}
                primary={own}
                mark={own ? <span aria-hidden="true" className="flex h-10 w-10 shrink-0 items-center justify-center rounded-lg bg-brand-accent text-brand-accent-foreground"><Smartphone className="h-5 w-5" /></span> : <KindMark kind={way.kind} />}
                title={own ? t('calls.line.ownPhone') : way.brand}
                price={price(way) ?? (own ? undefined : t('calls.line.haveOne'))}
                badge={own ? t('calls.line.instant') : undefined}
                gives={LINE_GIVES.map((key) => ({ key, label: t(`calls.line.gives.${key}`), icon: GIVES_ICON[key], has: way.gives.includes(key) }))}
                action={t(own ? 'calls.line.useOwn' : way.apply_url ? 'calls.line.start' : 'calls.line.connect')}
                loading={choose.isPending && choose.variables === way.kind}
                disabled={choose.isPending}
                onChoose={() => choose.mutate(way.kind)}
              />
            );
          })}
        </div>
      </SetupSteps>
    );
  }
  if (step === 1) {
    return (
      <SetupSteps {...frame} title={line?.name ?? recipe?.brand ?? ''} onBack={line ? undefined : () => choose.mutate(null)}>
        <ErrorCallout error={choose.error} />
        {line && <LineLights out={out} line={line} />}
        {recipe?.account_url && !recipe.apply_url && !line && (
          <Button asChild variant="outline" className="self-start">
            <a href={recipe.account_url} target="_blank" rel="noreferrer"><ExternalLink aria-hidden="true" className="h-4 w-4" />{t('calls.line.openAccount')}</a>
          </Button>
        )}
        {!line && recipe && out.setup && (
          <div className={recipe.apply_url ? 'grid items-start gap-5 md:grid-cols-2' : undefined}>
            {recipe.apply_url && <LineApply recipe={recipe} setup={out.setup} />}
            <ConnectKind
              kind={recipe.kind}
              capability={null}
              name={recipe.brand}
              onDone={() => {
                void invalidateCapabilities(client);
                void client.invalidateQueries({ queryKey: LINE_KEY });
              }}
            />
          </div>
        )}
        {line && needsLine(out) && line.kind !== OWN_PHONE && <LineForm line={line} onDone={() => undefined} />}
        {line && !needsLine(out) && <Button variant="ghost" className="self-start" onClick={() => onDone(false)}>{t('calls.line.later')}</Button>}
      </SetupSteps>
    );
  }
  if (step === 2 && line) {
    return (
      <SetupSteps {...frame} title={t('calls.line.test.title')}>
        <LineTest out={out} line={line} />
        <Button variant="ghost" className="self-start" onClick={() => setSkipped(true)}>{t('calls.line.later')}</Button>
      </SetupSteps>
    );
  }
  return (
    <SetupSteps {...frame} title={t(out.ready ? 'calls.line.ready' : 'calls.line.almost')}>
      {out.ready && <CheckCircle2 aria-hidden="true" className="h-16 w-16 text-success" />}
      {line && !out.ready && <LineLights out={out} line={line} />}
      <div className="flex flex-wrap gap-3">
        {out.ready && <Button size="lg" onClick={() => onDone(true)}><PhoneOutgoing aria-hidden="true" className="h-4 w-4" />{t('calls.line.firstCall')}</Button>}
        <Button size="lg" variant="outline" onClick={() => onDone(false)}>{t('calls.line.toCalls')}</Button>
      </div>
    </SetupSteps>
  );
}
