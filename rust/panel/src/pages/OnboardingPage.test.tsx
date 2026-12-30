import { expect, it } from 'vitest';
import { act, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { me, workspace, pendingOverdue, smsLine } from '@/test/fixtures';
import { billing, entitlement, payment } from '@/test/billing';
import { emptyKnowledge, knowledge } from '@/test/knowledge';
import { delayed, mockFetch, renderAt, withStatus } from '@/test/render';

it('first_run_resumes_after_reload_and_suspend', async () => {
  const answers = {'GET /api/auth/me':me,'GET /api/workspace':{...workspace,status:'active'},
    'GET /api/billing':{...billing,workspace_status:'active',payment:{...payment,confirmed:true},entitlement:{...entitlement,activated_at:'2026-10-24T11:00:00Z'}},
    'GET /api/work/pending':pendingOverdue,'GET /api/capabilities':[smsLine],'GET /api/knowledge':emptyKnowledge};
  mockFetch(answers);
  const first=renderAt('/onboarding');
  expect(await screen.findByText('Workspace is open')).toBeInTheDocument();
  // A server without `pending.knowledge` yet: the knowledge base's own read says the step.
  expect(await screen.findByText('Write a few lines in the knowledge base so the agents know you.')).toBeInTheDocument();
  expect(await screen.findByText('Connector verified')).toBeInTheDocument();
  expect(screen.getByText(/Your own agent scheduler/)).toBeInTheDocument();
  await userEvent.setup().click(screen.getByText('Team and agents'));
  expect(screen.getByRole('link',{name:'Connect an agent'})).toHaveAttribute('href','/agents?connect=1');
  first.unmount();
  answers['GET /api/workspace'].status='suspended'; answers['GET /api/billing'].workspace_status='suspended';
  const second=renderAt('/onboarding');
  expect(await screen.findByText('Workspace is suspended')).toBeInTheDocument();
  expect(await screen.findByText('Payment confirmed')).toBeInTheDocument();
  expect(screen.queryByRole('link',{name:'Connect an agent'})).not.toBeInTheDocument();
  await act(()=>second.router.navigate('/agents'));
  await waitFor(()=>expect(screen.queryByText('Workspace is suspended')).not.toBeInTheDocument());
  expect(JSON.stringify(second.client.getQueryCache().getAll())).not.toContain(billing.payment_reference);
});

it('keeps unpaid actions locked and derives confirmation and revocation from current billing', async()=>{
  mockFetch({'GET /api/auth/me':me,'GET /api/workspace':workspace,
    'GET /api/billing':{...billing,payment:{...payment,confirmed:true},entitlement:{...entitlement,revoked_at:'2026-10-24T12:00:00Z'}},
    'GET /api/work/pending':{...pendingOverdue,knowledge:{empty:true,revision:1,frame:null,derive_due:[]}}});
  renderAt('/onboarding');
  expect(await screen.findByText('Awaiting payment')).toBeInTheDocument();
  expect(await screen.findByText('Activation revoked')).toBeInTheDocument();
  // Step 2 can be done before payment.
  await userEvent.setup().click(screen.getByRole('heading',{name:'Knowledge base'}));
  expect(screen.getByRole('link',{name:'Open the knowledge base'})).toHaveAttribute('href','/knowledge');
  expect(screen.queryByRole('link',{name:'Invite team'})).not.toBeInTheDocument();
});

it('does not propose the knowledge base while its setup check is loading or failed',async()=>{
  const answers={'GET /api/auth/me':me,'GET /api/workspace':{...workspace,status:'active'},'GET /api/billing':billing,
    'GET /api/work/pending':delayed(200,{...pendingOverdue,knowledge:{empty:true,revision:1,frame:null,derive_due:[]}}),'GET /api/capabilities':[]};
  mockFetch(answers);const first=renderAt('/onboarding');
  const region=await screen.findByRole('region',{name:'Next step'});
  expect(within(region).queryByRole('link')).not.toBeInTheDocument();
  expect(await within(region).findByRole('link',{name:'Open this step'})).toHaveAttribute('href','/knowledge');
  first.unmount();
  mockFetch({...answers,'GET /api/work/pending':withStatus(503,{code:'INTERNAL',message:'unavailable',details:{}})});
  renderAt('/onboarding');const failed=await screen.findByRole('region',{name:'Next step'});
  expect(await within(failed).findByRole('button',{name:'Try again'})).toBeInTheDocument();
  expect(within(failed).queryByRole('link')).not.toBeInTheDocument();
});

it('keeps connection advice unavailable on a failed capability check and pauses suspended setup',async()=>{
  const answers={'GET /api/auth/me':me,'GET /api/workspace':{...workspace,status:'active'},'GET /api/billing':billing,
    'GET /api/work/pending':{...pendingOverdue,strategy:{approved:{version_id:'approved',number:1}},knowledge:{empty:false,revision:4,frame:1,derive_due:[]}},
    'GET /api/capabilities':withStatus(503,{code:'INTERNAL',message:'unavailable',details:{}})};
  mockFetch(answers);const first=renderAt('/onboarding');const region=await screen.findByRole('region',{name:'Next step'});
  expect(await within(region).findByRole('button',{name:'Try again'})).toBeInTheDocument();
  expect(within(region).queryByRole('link')).not.toBeInTheDocument();first.unmount();
  mockFetch({...answers,'GET /api/workspace':{...workspace,status:'suspended'}});renderAt('/onboarding');
  const paused=await screen.findByRole('region',{name:'Next step'});
  expect(within(paused).getByText('Setup is paused')).toBeInTheDocument();
  expect(within(paused).queryByRole('link')).not.toBeInTheDocument();
});

it('recognizes grandfathered access without claiming a bank transfer was confirmed',async()=>{
  mockFetch({'GET /api/auth/me':me,'GET /api/workspace':{...workspace,status:'active'},
    'GET /api/billing':{...billing,workspace_status:'active',entitlement:{...entitlement,source:'grandfathered',payment_id:null,activated_at:'2026-10-24T11:00:00Z'}},
    'GET /api/work/pending':pendingOverdue,'GET /api/capabilities':[],'GET /api/team':[],'GET /api/api-keys':[]});
  renderAt('/onboarding');
  expect(await screen.findByText('Grandfathered permanent entitlement')).toBeInTheDocument();
  expect(screen.queryByText('Awaiting payment confirmation')).not.toBeInTheDocument();
  expect(screen.queryByText('Payment confirmed')).not.toBeInTheDocument();
});

it('marks step 2 done once a card has text, from the knowledge base read when the pending work does not say it', async()=>{
  mockFetch({'GET /api/auth/me':me,'GET /api/workspace':{...workspace,status:'active'},
    'GET /api/billing':{...billing,workspace_status:'active',payment:{...payment,confirmed:true},entitlement:{...entitlement,activated_at:'2026-10-24T11:00:00Z'}},
    'GET /api/work/pending':pendingOverdue,'GET /api/capabilities':[],'GET /api/knowledge':knowledge});
  renderAt('/onboarding');
  expect(await screen.findByText('The knowledge base has text; the agents use it.')).toBeInTheDocument();
  const region=await screen.findByRole('region',{name:'Next step'});
  expect(await within(region).findByRole('link',{name:'Open this step'})).not.toHaveAttribute('href','/knowledge');
});
