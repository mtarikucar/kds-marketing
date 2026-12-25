import { useState, type FormEvent } from 'react';
import { useMutation, useQuery } from '@tanstack/react-query';
import { Bot, Clock, Eye, Image, PenLine, Sparkles, UserRound } from 'lucide-react';
import type { Material } from '@/api/materials';
import { postRequest } from '@/api/postsPage';
import { contentOwn, projectGet, projectsList, projectUpdate } from '@/api/projects';
import { useSession } from '@/auth/useSession';
import { ErrorCallout } from '@/components/ErrorCallout';
import { QueryState } from '@/components/QueryState';
import { WayCard } from '@/components/setup/WayCard';
import { Button, Textarea } from '@/components/ui';
import { useDraftKey } from '@/lib/leads';
import { MaterialPreview } from '../materials/MaterialsShared';
import { FilePicker } from './MaterialsPath';
import { AgentWaits, formClass, type StepProps } from './parts';
import { useGuideWords } from './words';

function useContents() {
  const workspaceId = useSession().data?.current_workspace;
  return useQuery({ queryKey: ['guide-contents', workspaceId], queryFn: () => projectsList(), enabled: !!workspaceId });
}

export function ContentStep({ step, draft, done }: StepProps) {
  const copy = useGuideWords().content;
  const words = useGuideWords();
  const [own, setOwn] = useState(false);
  const [files, setFiles] = useState<Material[]>([]);
  const keys = useDraftKey();
  const contents = useContents();
  // Handed to an agent and not finished yet: the person sees it wait, or makes it after all.
  const asked = contents.data?.projects.find((p) => !p.packages?.length);
  const text = draft.value('text');
  const ask = useMutation({
    mutationFn: () => postRequest({ request_key: keys.keyFor(['ask', text]), text: text.trim(), file_ids: [] }),
    onSuccess: async () => { await contents.refetch(); await done(); },
  });
  const make = useMutation({
    mutationFn: async () => {
      const material_ids = files.map((f) => f.id);
      const out = await contentOwn({ request_key: keys.keyFor(['own', text, material_ids]), text: text.trim(), material_ids });
      // The agent is not left making what the person just made.
      if (asked) await projectUpdate(asked.id, { expected_revision: asked.revision, archived: true });
      return out;
    },
    onSuccess: done,
  });
  const written = <Textarea aria-label={copy.label} placeholder={copy.hint} rows={5} maxLength={2000} value={text} onChange={(e) => draft.set('text', e.target.value)} />;
  if (step === 'tell') {
    const ready = !!text.trim();
    const submit = (e: FormEvent) => { e.preventDefault(); if (ready) draft.goTo('make'); };
    return (
      <form className={formClass} onSubmit={submit}>
        {written}
        <Button type="submit" size="lg" className="self-end" disabled={!ready}>{words.next}</Button>
      </form>
    );
  }
  if (own) {
    const ready = !!text.trim() && files.length > 0;
    return (
      <form className={formClass} onSubmit={(e) => { e.preventDefault(); if (ready && !make.isPending) make.mutate(); }}>
        <FilePicker picked={files} onPick={setFiles} />
        {written}
        <ErrorCallout error={make.error} />
        <div className="flex items-center justify-between gap-2">
          <Button type="button" variant="ghost" onClick={() => setOwn(false)}><Bot aria-hidden="true" className="h-4 w-4" />{copy.agent}</Button>
          <Button type="submit" size="lg" disabled={!ready} loading={make.isPending}>{copy.finish}</Button>
        </div>
      </form>
    );
  }
  return (
    <QueryState query={contents}>
      {asked ? <AgentWaits need="content" title={copy.waiting} what={asked.brief} words={copy} onInstead={() => { if (!text) draft.set('text', asked.brief); setOwn(true); }} /> : (
        <div className="flex flex-col gap-4">
          <div className="grid gap-4 md:grid-cols-2">
            <WayCard
              title={copy.self} primary action={copy.selfDo} onChoose={() => setOwn(true)}
              mark={<UserRound aria-hidden="true" className="h-6 w-6 text-primary" />}
              gives={[PenLine, Image, Clock].map((icon, i) => ({ key: String(i), icon, label: copy.selfGives[i], has: true }))}
            />
            <WayCard
              title={copy.agent} action={copy.agentDo} loading={ask.isPending} onChoose={() => ask.mutate()}
              mark={<Bot aria-hidden="true" className="h-6 w-6 text-primary" />}
              gives={[PenLine, Sparkles, Eye].map((icon, i) => ({ key: String(i), icon, label: copy.agentGives[i], has: true }))}
            />
          </div>
          <ErrorCallout error={ask.error} />
        </div>
      )}
    </QueryState>
  );
}

/** The content as it goes out: its pictures and its words. */
export function ContentResult() {
  const contents = useContents();
  const ready = contents.data?.projects.find((p) => p.packages?.length);
  const detail = useQuery({ queryKey: ['guide-content', ready?.id, ready?.revision], queryFn: () => projectGet(ready!.id), enabled: !!ready });
  const version = ready?.packages?.at(-1)?.versions[0];
  const shown = version?.material_ids.flatMap((id) => detail.data?.materials.find((f) => f.id === id) ?? []) ?? [];
  return (
    <QueryState query={contents}>
      {version && (
        <article className="max-w-md overflow-hidden rounded-2xl border border-border bg-surface shadow-sm">
          <div className="flex snap-x overflow-x-auto bg-surface-muted [&_img]:aspect-square [&_img]:w-full [&_img]:object-cover">
            {shown.map((file) => <div key={file.id} className="w-full shrink-0 snap-center"><MaterialPreview material={file} controls /></div>)}
          </div>
          <p className="whitespace-pre-line p-4 text-sm [overflow-wrap:anywhere]">{version.text}</p>
        </article>
      )}
    </QueryState>
  );
}
