import { useState } from 'react';
import { useMutation, useQueryClient } from '@tanstack/react-query';
import { Server } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { declareCapability, updateCapability } from '@/api/capabilities';
import { setCredentials } from '@/api/connectors';
import { wireFlow } from '@/api/flow';
import type { CapabilityOut } from '@/api/types';
import { useSession } from '@/auth/useSession';
import { ErrorCallout } from '@/components/ErrorCallout';
import { Button, Input, Textarea } from '@/components/ui';
import { flowKey } from '@/lib/flow';
import { invalidateCapabilities } from '@/pages/capabilities/queries';

/** A key for a source of the workspace's own (`other`): 2 to 40 of `a-z`, `0-9`, `_`, `-`. */
export function sourceKey(name: string): string {
  const map: Record<string, string> = { ç: 'c', ğ: 'g', ı: 'i', ö: 'o', ş: 's', ü: 'u', â: 'a', î: 'i', û: 'u' };
  const key = name.toLocaleLowerCase('tr').split('').map(ch => map[ch] ?? ch).join('')
    .normalize('NFKD').replace(/[^a-z0-9_-]+/g, '-').replace(/^-+|-+$/g, '').slice(0, 40).replace(/-+$/, '');
  return key.length >= 2 ? key : `kaynak-${key}`.slice(0, 40);
}

/**
 * Any source of the workspace's own (owner 2026-12-15: whatever a module may use, swapped without
 * a code change). With an address Jeeta reaches it over MCP and the module's agent calls it
 * through Jeeta; without one it is a tool the agent holds itself and uses as its description
 * says. Attached to `modules`' chosen one as it is saved, when one is chosen.
 */
export function OwnSourceForm({ modules, initial, onDone }: {
  modules: readonly { id: string; name: string }[];
  initial: string | null;
  onDone: (out: CapabilityOut) => void;
}) {
  const { t } = useTranslation();
  const client = useQueryClient();
  const workspaceId = useSession().data?.current_workspace;
  const [name, setName] = useState('');
  const [about, setAbout] = useState('');
  const [endpoint, setEndpoint] = useState('');
  const [token, setToken] = useState('');
  const [module, setModule] = useState(initial ?? '');
  const save = useMutation({
    mutationFn: async () => {
      const description = about.trim();
      let out: CapabilityOut;
      if (endpoint.trim()) {
        out = await setCredentials({ kind_key: 'tool_mcp', name: name.trim(), credential: { kind: 'mcp_bearer', endpoint: endpoint.trim(), token } });
        if (description) out = await updateCapability(out.capability.id, { description });
      } else {
        out = await declareCapability({ kind_key: 'other', key_detail: sourceKey(name), name: name.trim(), description });
      }
      if (module) await wireFlow({ from: `src:${out.capability.id}`, to: module, connected: true });
      return out;
    },
    onSuccess: async (out) => {
      await Promise.all([client.invalidateQueries({ queryKey: flowKey(workspaceId) }), invalidateCapabilities(client)]);
      onDone(out);
    },
  });
  return <form className="flex flex-col gap-3" onSubmit={e => { e.preventDefault(); save.mutate(); }}>
    <label className="flex flex-col gap-1 text-sm"><span className="font-medium">{t('connect.own.name')}</span>
      <Input required value={name} onChange={e => setName(e.target.value)} placeholder={t('connect.own.nameHint')} /></label>
    <label className="flex flex-col gap-1 text-sm"><span className="font-medium">{t('connect.own.about')}</span>
      <Textarea rows={3} value={about} maxLength={500} onChange={e => setAbout(e.target.value)} placeholder={t('connect.own.aboutHint')} /></label>
    <label className="flex flex-col gap-1 text-sm"><span className="font-medium">{t('connect.own.endpoint')}</span>
      <Input type="url" inputMode="url" value={endpoint} onChange={e => setEndpoint(e.target.value)} placeholder="https://…/mcp" /></label>
    {endpoint.trim() && <label className="flex flex-col gap-1 text-sm"><span className="font-medium">{t('connect.mcp.token')}</span>
      <Input required type="password" autoComplete="new-password" value={token} onChange={e => setToken(e.target.value)} /></label>}
    {modules.length > 0 && <label className="flex flex-col gap-1 text-sm"><span className="font-medium">{t('connect.own.module')}</span>
      <select className="h-10 rounded-md border border-border bg-background px-3 text-sm" value={module} onChange={e => setModule(e.target.value)}>
        <option value="">{t('connect.own.noModule')}</option>
        {modules.map(m => <option key={m.id} value={m.id}>{m.name}</option>)}
      </select>
    </label>}
    <ErrorCallout error={save.error} />
    <Button type="submit" size="sm" className="self-start" loading={save.isPending}><Server className="h-4 w-4" aria-hidden="true" />{t('connect.own.submit')}</Button>
  </form>;
}
