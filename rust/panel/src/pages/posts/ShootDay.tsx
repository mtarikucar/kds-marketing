import { useId, useState } from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { CalendarCheck, UserRound } from 'lucide-react';
import { istanbulDay, shootPlan, type ShootRequest } from '@/api/materials';
import { listTeam } from '@/api/team';
import { useSession } from '@/auth/useSession';
import { Button, Checkbox, Dialog, DialogContent, DialogDescription, DialogTitle, Input } from '@/components/ui';
import { can } from '@/lib/roles';
import { StudioError } from '../StudioShared';

const COPY = {
  tr: {
    none: 'Kim, ne gün çekecek?', by: (d: string) => `En geç ${d}`, title: 'Çekim günü', body: 'Hepsi bir günde çekilir. 7 ve 2 gün kala e-posta gider.',
    who: 'Kim çekecek?', email: 'E-postası', day: 'Hangi gün?', later: 'Sonraki çekimler de bu kişinin', save: 'Kaydet', close: 'Vazgeç', last: (d: string) => `İlk paylaşıma yetişmesi için en geç ${d}`,
  },
  en: {
    none: 'Who films, and when?', by: (d: string) => `By ${d}`, title: 'Filming day', body: 'Everything is filmed in one day. An email goes out 7 and 2 days before.',
    who: 'Who films?', email: 'Their email', day: 'Which day?', later: 'They film what comes later too', save: 'Save', close: 'Cancel', last: (d: string) => `By ${d} to be in time for the first post`,
  },
};

/** Who films everything on the list, and on which one day (`studio.shoot_plan`). */
export function ShootDay({ asks }: { asks: ShootRequest[] }) {
  const { i18n } = useTranslation();
  const copy = i18n.language?.startsWith('en') ? COPY.en : COPY.tr;
  const session = useSession();
  const [open, setOpen] = useState(false);
  if (!asks.length || !can(session.data, 'materials.work')) return null;
  const say = (day: string) => new Date(`${day}T12:00:00`).toLocaleDateString(i18n.language, { day: 'numeric', month: 'long', weekday: 'long' });
  const today = istanbulDay(new Date());
  const days = asks.map((q) => q.by).filter((d): d is string => !!d && d >= today).sort();
  const people = [...new Set(asks.map((q) => q.person?.name).filter(Boolean))];
  return (
    <>
      <button type="button" onClick={() => setOpen(true)} className="mt-2 flex w-full flex-col gap-1 rounded-lg border border-border bg-background p-2 text-left text-[0.8125rem] hover:border-primary focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring">
        {people.length === 0 && !asks.some((q) => q.plan?.day) ? <span className="flex items-center gap-1.5 font-medium text-warning"><UserRound aria-hidden="true" className="h-4 w-4" />{copy.none}</span> : (
          <>
            {people.length > 0 && <span className="flex items-center gap-1.5 font-medium"><UserRound aria-hidden="true" className="h-4 w-4 text-muted-foreground" />{people.join(', ')}</span>}
            {days[0] && <span className="flex items-center gap-1.5 text-muted-foreground"><CalendarCheck aria-hidden="true" className="h-4 w-4" />{asks.some((q) => q.plan?.day === days[0]) ? say(days[0]) : copy.by(say(days[0]))}</span>}
          </>
        )}
      </button>
      {open && <ShootDayDialog asks={asks} first={days[0]} say={say} onClose={() => setOpen(false)} />}
    </>
  );
}

function ShootDayDialog({ asks, first, say, onClose }: { asks: ShootRequest[]; first?: string; say: (day: string) => string; onClose: () => void }) {
  const { i18n } = useTranslation();
  const copy = i18n.language?.startsWith('en') ? COPY.en : COPY.tr;
  const client = useQueryClient();
  const list = useId();
  const known = asks.find((q) => q.person)?.person;
  const [name, setName] = useState(known?.name ?? '');
  const [email, setEmail] = useState(known?.email ?? '');
  const [day, setDay] = useState(asks.find((q) => q.plan?.day)?.plan?.day ?? first ?? '');
  const [later, setLater] = useState(true);
  const team = useQuery({ queryKey: ['team', 'shoot'], queryFn: listTeam, retry: false });
  const members = (team.data ?? []).filter((x) => x.status === 'active' && x.display_name);
  const save = useMutation({
    mutationFn: () => shootPlan({
      day: day || null,
      ...(name.trim() ? { person: { name: name.trim(), ...(email.trim() ? { email: email.trim() } : {}) }, from_now_on: later } : {}),
    }),
    onSuccess: async () => {
      await Promise.all([client.invalidateQueries({ queryKey: ['ideas'] }), client.invalidateQueries({ queryKey: ['posts'] })]);
      onClose();
    },
  });
  const label = 'flex flex-col gap-1 text-sm font-medium';
  return (
    <Dialog open onOpenChange={(o) => { if (!o && !save.isPending) onClose(); }}>
      <DialogContent className="max-w-md">
        <DialogTitle>{copy.title}</DialogTitle>
        <DialogDescription>{copy.body}</DialogDescription>
        <form className="flex flex-col gap-3" onSubmit={(e) => { e.preventDefault(); if (!save.isPending) save.mutate(); }}>
          <label className={label}>{copy.who}
            <Input
              required list={list} maxLength={80} autoComplete="off" value={name}
              onChange={(e) => {
                setName(e.target.value);
                const member = members.find((x) => x.display_name === e.target.value);
                if (member) setEmail(member.email);
              }}
            />
          </label>
          <datalist id={list}>{members.map((x) => <option key={x.membership_id} value={x.display_name!} />)}</datalist>
          <label className={label}>{copy.email}<Input type="email" maxLength={254} value={email} onChange={(e) => setEmail(e.target.value)} /></label>
          <label className={label}>{copy.day}<Input type="date" className="w-auto self-start" min={istanbulDay(new Date())} value={day} onChange={(e) => setDay(e.target.value)} />
            {first && <span className="text-xs font-normal text-muted-foreground">{copy.last(say(first))}</span>}
          </label>
          <label className="flex items-center gap-2 text-sm"><Checkbox checked={later} onCheckedChange={(v) => setLater(v === true)} />{copy.later}</label>
          <StudioError error={save.error} />
          <div className="flex justify-end gap-2">
            <Button type="button" variant="ghost" disabled={save.isPending} onClick={onClose}>{copy.close}</Button>
            <Button type="submit" loading={save.isPending} disabled={!name.trim()}>{copy.save}</Button>
          </div>
        </form>
      </DialogContent>
    </Dialog>
  );
}
