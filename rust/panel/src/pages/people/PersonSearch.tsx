import { useQuery } from '@tanstack/react-query';
import { UserRound } from 'lucide-react';
import { searchPeople } from '@/api/inbox';
import { useSession } from '@/auth/useSession';
import { Field, Input } from '@/components/ui';

/** One person by name, or a phone number as typed: those whose name matches are offered under the field. */
export function PersonSearch({ label, hint, value, picked, onType, onPick }: {
  label: string;
  hint?: string;
  value: string;
  picked: { id: string; name: string } | null;
  onType: (value: string) => void;
  onPick: (person: { id: string; name: string }) => void;
}) {
  const workspaceId = useSession().data?.current_workspace;
  const q = value.trim();
  // A number is called as it is; only a name is looked up.
  const byName = !picked && q.length > 1 && /\p{L}/u.test(q);
  const found = useQuery({ queryKey: ['people-picker', workspaceId, q], queryFn: () => searchPeople(q, 5), enabled: byName });
  const people = byName ? (found.data ?? []).filter((p) => !p.erased_at && !p.merged_into) : [];
  return (
    <div className="flex flex-col gap-2">
      <Field label={label} hint={hint}>
        {(ids) => <Input id={ids.id} aria-describedby={ids.describedBy} value={value} autoComplete="off" onChange={(e) => onType(e.target.value)} required />}
      </Field>
      {people.length > 0 && (
        <ul className="flex flex-col overflow-hidden rounded-xl border border-border">
          {people.map((p) => (
            <li key={p.id}>
              <button type="button" className="flex w-full items-center gap-2 px-3 py-2.5 text-left text-sm hover:bg-surface-muted focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring" onClick={() => onPick({ id: p.id, name: p.display_name })}>
                <UserRound aria-hidden="true" className="h-4 w-4 text-muted-foreground" />
                {p.display_name}
              </button>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
