import { useState } from 'react';
import { useMutation, useQuery } from '@tanstack/react-query';
import { ShieldCheck } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { useSearchParams } from 'react-router-dom';
import { isApiError } from '@/api/client';
import { decideConsent, getConsent } from '@/api/oauth';
import type { ConsentView, ConsentWorkspace, Permission } from '@/api/types';
import { useOptionalSession } from '@/auth/useSession';
import { ErrorCallout } from '@/components/ErrorCallout';
import { Button, Callout, Checkbox, Label, PageHeader, RadioGroup, RadioGroupItem, Spinner } from '@/components/ui';
import { browser } from '@/lib/browser';
import { roleLabel } from '@/lib/roles';
import { useConsentCopy, type ConsentCopy } from './copy';

/** The query key of the request the page shows. */
const consentKey = (handle: string) => ['oauth', 'consent', handle] as const;

/** The refusal that ends the page: no request, an answered or expired one, another person's. */
function Refused({ copy, error }: { copy: ConsentCopy; error: unknown }) {
  if (isApiError(error) && error.status === 404) return <Callout tone="warning">{copy('gone')}</Callout>;
  if (isApiError(error) && error.status === 403) return <Callout tone="danger">{copy('taken')}</Callout>;
  return <ErrorCallout error={error} />;
}

/**
 * `/oauth/consent?request=<handle>`: where the MCP endpoint's authorization server sends a
 * person whose agent client (a Claude connector) asks to connect. Signed out, the read answers
 * `401` and the panel signs the person in and comes back here. The page says who is asking (the
 * client's name, and the trusted host its identity document was fetched from, which a look-alike
 * name cannot fake), lets the person pick one of the workspaces they may connect agents in and
 * the permissions to grant (never more than their role holds there, each said as a sentence), and
 * then leaves for the address the server answers: the client's own, with the code or the refusal.
 */
export function OAuthConsentPage() {
  const copy = useConsentCopy();
  const [params] = useSearchParams();
  const handle = params.get('request') ?? '';
  const consent = useQuery({
    queryKey: consentKey(handle),
    queryFn: () => getConsent(handle),
    enabled: handle !== '',
    retry: false,
    // Every read hands out a new consent token: read once, keep it.
    staleTime: Infinity,
    gcTime: Infinity,
    refetchOnWindowFocus: false,
    refetchOnReconnect: false,
  });

  if (!handle) return <Callout tone="warning">{copy('missing')}</Callout>;
  if (consent.isPending) {
    return (
      <p className="flex items-center gap-2 text-sm text-muted-foreground">
        <Spinner /> {copy('loading')}
      </p>
    );
  }
  if (consent.isError) return <Refused copy={copy} error={consent.error} />;
  return <ConsentForm key={consent.data.consent_token} handle={handle} view={consent.data} copy={copy} />;
}

function ConsentForm({ handle, view, copy }: { handle: string; view: ConsentView; copy: ConsentCopy }) {
  const { t } = useTranslation();
  const me = useOptionalSession().data;
  const first = view.workspaces[0];
  const [workspaceId, setWorkspaceId] = useState<string | undefined>(first?.id);
  const workspace: ConsentWorkspace | undefined = view.workspaces.find((w) => w.id === workspaceId);
  const [chosen, setChosen] = useState<Permission[]>(first?.permissions ?? []);
  const [leaving, setLeaving] = useState(false);

  const decide = useMutation({
    mutationFn: (approve: boolean) =>
      decideConsent(handle, approve
        ? { approve, workspace_id: workspaceId, permissions: chosen, consent_token: view.consent_token }
        : { approve, consent_token: view.consent_token }),
    onSuccess: (out) => {
      setLeaving(true);
      browser.assign(out.redirect_to);
    },
  });

  const pickWorkspace = (id: string) => {
    setWorkspaceId(id);
    setChosen(view.workspaces.find((w) => w.id === id)?.permissions ?? []);
  };
  const toggle = (p: Permission, on: boolean) =>
    setChosen((list) => (on ? [...list, p] : list.filter((x) => x !== p)));

  const locked = view.locked_slug !== null;
  const canApprove = !!workspace && chosen.length > 0 && !decide.isPending && !leaving;
  const decideError = decide.error;

  if (leaving) {
    return (
      <p className="flex items-center gap-2 text-sm text-muted-foreground">
        <Spinner /> {copy('redirecting', { host: view.redirect_host })}
      </p>
    );
  }

  return (
    <div className="flex flex-col gap-6">
      <PageHeader title={copy('title', { client: view.client.name })} />
      <Callout tone="info" icon={<ShieldCheck className="h-4 w-4" aria-hidden="true" />}>
        <p>{copy('verified', { host: view.client.host })}</p>
        <p className="mt-1 text-caption text-muted-foreground [overflow-wrap:anywhere]">
          {copy('identity')}: <span className="font-mono">{view.client.id}</span>
        </p>
      </Callout>
      {me && <p className="text-sm text-muted-foreground">{copy('signedInAs', { name: me.display_name || me.email })}</p>}

      {view.workspaces.length === 0 ? (
        <Callout tone="warning">{locked ? copy('notMember') : copy('noWorkspace')}</Callout>
      ) : (
        <>
          <fieldset className="flex flex-col gap-3">
            <legend className="mb-2 text-sm font-medium">{copy('workspaceLegend')}</legend>
            {locked ? (
              <p className="text-sm">{copy('workspaceLocked', { name: first.name })}</p>
            ) : (
              <>
                <RadioGroup value={workspaceId} onValueChange={pickWorkspace} className="flex flex-col gap-2">
                  {view.workspaces.map((w) => (
                    <div key={w.id} className="flex items-start gap-2">
                      <RadioGroupItem id={`ws-${w.id}`} value={w.id} className="mt-0.5" />
                      <Label htmlFor={`ws-${w.id}`} className="flex flex-col gap-0.5 font-normal">
                        <span className="font-medium">{w.name}</span>
                        <span className="text-caption text-muted-foreground">{copy('roleLine', { role: roleLabel(t, w.role_key) })}</span>
                      </Label>
                    </div>
                  ))}
                </RadioGroup>
                <p className="text-caption text-muted-foreground">{copy('workspaceHelp')}</p>
              </>
            )}
          </fieldset>

          <fieldset className="flex flex-col gap-3">
            <legend className="mb-2 text-sm font-medium">{copy('permissionsLegend')}</legend>
            {workspace && workspace.permissions.length > 0 ? (
              <ul className="flex flex-col gap-2">
                {workspace.permissions.map((p) => (
                  <li key={p} className="flex items-start gap-2">
                    <Checkbox
                      id={`perm-${p}`}
                      checked={chosen.includes(p)}
                      onCheckedChange={(state) => toggle(p, state === true)}
                      className="mt-0.5"
                    />
                    <Label htmlFor={`perm-${p}`} className="text-sm font-normal leading-5">{copy.permission(p)}</Label>
                  </li>
                ))}
              </ul>
            ) : (
              <p className="text-sm text-muted-foreground">{copy('nothingOffered')}</p>
            )}
            <p className="text-caption text-muted-foreground">{copy('permissionsHelp')}</p>
            {workspace && workspace.permissions.length > 0 && chosen.length === 0 && (
              <p className="text-caption text-danger">{copy('noneChosen')}</p>
            )}
          </fieldset>
        </>
      )}

      {decideError ? (
        isApiError(decideError) && (decideError.status === 404 || decideError.status === 403) ? (
          <Callout tone="danger">{decideError.status === 404 ? copy('gone') : copy('stale')}</Callout>
        ) : (
          <ErrorCallout error={decideError} />
        )
      ) : null}

      <Callout tone="warning">{copy('startedHere')}</Callout>
      <div className="flex flex-col gap-2 sm:flex-row-reverse">
        <Button size="lg" disabled={!canApprove} loading={decide.isPending && decide.variables === true} onClick={() => decide.mutate(true)}>
          {copy('approve')}
        </Button>
        <Button size="lg" variant="outline" disabled={decide.isPending} loading={decide.isPending && decide.variables === false} onClick={() => decide.mutate(false)}>
          {copy('refuse')}
        </Button>
      </div>
      <p className="text-caption text-muted-foreground">
        {copy('returnTo', { host: view.redirect_host })} {copy('revokeLater')}
      </p>
    </div>
  );
}
