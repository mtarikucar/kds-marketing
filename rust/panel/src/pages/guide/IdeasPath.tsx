import type { FormEvent } from 'react';
import { useMutation, useQuery } from '@tanstack/react-query';
import { Clapperboard, Lightbulb, Sparkles } from 'lucide-react';
import { Link } from 'react-router-dom';
import { listIdeas, proposeIdea, startIdea } from '@/api/ideas';
import { StartBlocked } from '../ideas/StartBlocked';
import { useSession } from '@/auth/useSession';
import { ErrorCallout } from '@/components/ErrorCallout';
import { QueryState } from '@/components/QueryState';
import { Button, Textarea } from '@/components/ui';
import { useInstalled } from '@/lib/modules';
import { formClass, Line, type StepProps } from './parts';
import { useGuideWords } from './words';

function useNewest() {
  const workspaceId = useSession().data?.current_workspace;
  // The key the ideas' own screen reads under: it opens with what this shows.
  const query = useQuery({ queryKey: ['ideas', workspaceId], queryFn: () => listIdeas([], 100), enabled: !!workspaceId });
  return { query, ideas: query.data?.ideas ?? [] };
}

export function IdeasStep({ step, draft, done }: StepProps) {
  const copy = useGuideWords();
  const { query, ideas } = useNewest();
  const write = useMutation({
    mutationFn: () => proposeIdea({ title: draft.value('title').trim(), angle: draft.value('angle').trim() }),
    onSuccess: done,
  });
  const idea = ideas.find((i) => i.status === 'accepted' || i.status === 'new') ?? ideas[0];
  const start = useMutation({ mutationFn: () => startIdea(idea!.id), onSuccess: done });
  if (step === 'start') {
    return (
      <QueryState query={query}>
        {idea && (
          <div className={formClass}>
            <IdeaLines title={idea.title} angle={idea.angle} />
            <StartBlocked idea={idea} />
            <ErrorCallout error={start.error} />
            <Button size="lg" className="self-end" disabled={!!idea.start_blocked} loading={start.isPending} onClick={() => start.mutate()}><Sparkles aria-hidden="true" className="h-4 w-4" />{copy.ideas.start}</Button>
          </div>
        )}
      </QueryState>
    );
  }
  const ready = !!draft.value('title').trim();
  const submit = (e: FormEvent) => { e.preventDefault(); if (ready && !write.isPending) write.mutate(); };
  return (
    <form className={formClass} onSubmit={submit}>
      <Line label={copy.ideas.label} placeholder={copy.ideas.hint} maxLength={160} value={draft.value('title')} onChange={(e) => draft.set('title', e.target.value)} />
      <label className="block space-y-1.5 text-sm">
        <span className="font-medium">{copy.ideas.angle}</span>
        <Textarea placeholder={copy.ideas.angleHint} rows={3} maxLength={1000} value={draft.value('angle')} onChange={(e) => draft.set('angle', e.target.value)} />
      </label>
      <ErrorCallout error={write.error} />
      <Button type="submit" size="lg" className="self-end" disabled={!ready} loading={write.isPending}>{copy.next}</Button>
    </form>
  );
}

function IdeaLines({ title, angle }: { title: string; angle: string }) {
  return (
    <div className="flex min-w-0 items-start gap-4">
      <span aria-hidden="true" className="flex h-11 w-11 shrink-0 items-center justify-center rounded-xl bg-warning-subtle text-warning"><Lightbulb className="h-5 w-5" /></span>
      <div className="min-w-0">
        <p className="text-h3 [overflow-wrap:anywhere]">{title}</p>
        {angle && <p className="mt-1 text-sm text-muted-foreground [overflow-wrap:anywhere]">{angle}</p>}
      </div>
    </div>
  );
}

export function IdeasResult() {
  const copy = useGuideWords();
  const studio = useInstalled('content');
  const { query, ideas } = useNewest();
  const idea = ideas.find((i) => i.status === 'in_production');
  return (
    <QueryState query={query}>
      {idea && (
        <div className={formClass}>
          <IdeaLines title={idea.title} angle={idea.angle} />
          {studio && <Button asChild variant="outline" className="self-start"><Link to="/content"><Clapperboard aria-hidden="true" className="h-4 w-4" />{copy.ideas.studio}</Link></Button>}
        </div>
      )}
    </QueryState>
  );
}
