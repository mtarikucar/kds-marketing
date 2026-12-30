import { LegacyRedirect, PostsRedirect } from '@/layout/LegacyRedirect';
import { IdeasScreen, ResultsScreen } from '@/pages/modules/WorkScreens';
import { UsersPage } from '@/pages/UsersPage';
import { OwnModulesPage } from '@/pages/own/OwnModulesPage';
import { OwnTabs } from '@/pages/own/OwnTabs';
import { SetupPage } from '@/pages/setup/SetupPage';
import { ModulePosts, PostsPage } from '@/pages/PostsPage';
import { AdsPage } from '@/pages/ads/AdsPage';
import { BillingPage } from '@/pages/BillingPage';
import { OnboardingPage } from '@/pages/OnboardingPage';
import { Navigate, type RouteObject } from 'react-router-dom';
import { AppRoot } from '@/layout/AppRoot';
import { PlatformShell } from '@/layout/PlatformShell';
import { PublicLayout } from '@/layout/PublicLayout';
import { Shell } from '@/layout/Shell';
import { PlanPage } from '@/pages/PlanPage';
import { ReportPage } from '@/pages/ReportPage';
import { IntakePage } from '@/pages/IntakePage';
import { ShootPage } from '@/pages/ShootPage';
import { AcceptInvitePage } from '@/pages/AcceptInvitePage';
import { AgentsPage } from '@/pages/AgentsPage';
import { BudgetPage } from '@/pages/BudgetPage';
import { CallDetail } from '@/pages/CallDetail';
import { CallsPage } from '@/pages/CallsPage';
import { DesignPage } from '@/pages/DesignPage';
import { SalesPage } from '@/pages/SalesPage';
import { ShowcaseModulePage } from '@/pages/showcase/ModulePage';
import { ShowcasePage } from '@/pages/showcase/ShowcasePage';
import { CapabilitiesPage } from '@/pages/CapabilitiesPage';
import { ConnectPage } from '@/pages/ConnectPage';
import { INBOX_MODULES } from '@/pages/InboxPage';
import { CommentsRedirect, InboxScreen } from '@/pages/InboxScreen';
import { InboxNumbers, InboxSetup } from '@/pages/InboxSetup';
import { ProspectsPage } from '@/pages/ProspectsPage';
import { ResearchTasksPage } from '@/pages/ResearchTasksPage';
import { OutreachPage } from '@/pages/OutreachPage';
import { OutreachCampaign } from '@/pages/OutreachCampaign';
import { OutreachSettings } from '@/pages/OutreachSettings';
import { EmailSettingsPage } from '@/pages/email/EmailSettingsPage';
import { OutreachTemplates } from '@/pages/OutreachTemplates';
import { InboxMerges } from '@/pages/InboxMerges';
import { ModuleDetailPage } from '@/pages/modules/ModuleDetailPage';
import { StartOr } from '@/pages/guide/StartScreen';
import { FlowPage } from '@/pages/flow/FlowPage';
import { ModuleGate } from '@/layout/ModuleGate';
import { LoginPage } from '@/pages/LoginPage';
import { NotFoundPage } from '@/pages/NotFoundPage';
import { OAuthCallbackPage } from '@/pages/OAuthCallbackPage';
import { OAuthConsentPage } from '@/pages/oauth/OAuthConsentPage';
import { RegisterPage } from '@/pages/RegisterPage';
import { ForgotPasswordPage } from '@/pages/ForgotPasswordPage';
import { ResetPasswordPage } from '@/pages/ResetPasswordPage';
import { VerifyEmailPage } from '@/pages/VerifyEmailPage';
import { KnowledgePage } from '@/pages/KnowledgePage';
import { DistributionPage } from '@/pages/DistributionPage';
import { PlatformLoginPage } from '@/pages/platform/PlatformLoginPage';
import { PaymentsPage } from '@/pages/platform/PaymentsPage';
import { HealthPage } from '@/pages/platform/HealthPage';
import { WorkspacesPage } from '@/pages/platform/WorkspacesPage';

/** React Router v7 behaviour, opted into now (also silences the v6 deprecation warnings). */
export const ROUTER_FUTURE = {
  v7_fetcherPersist: true,
  v7_normalizeFormMethod: true,
  v7_partialHydration: true,
  v7_relativeSplatPath: true,
  v7_skipActionErrorRevalidation: true,
} as const;

/** Passed to `<RouterProvider future>`. */
export const PROVIDER_FUTURE = { v7_startTransition: true } as const;

/** Every page of the panel. The server answers each of these paths with `index.html`. */
export const routes: RouteObject[] = [
  {
    element: <AppRoot />,
    children: [
      {
        element: <PublicLayout />,
        children: [
          { path: '/login', element: <LoginPage /> },
          { path: '/register', element: <RegisterPage /> },
          { path: '/forgot-password', element: <ForgotPasswordPage /> },
          // Where the mailed reset link points (`/reset-password?token=…`).
          { path: '/reset-password', element: <ResetPasswordPage /> },
          // Where the mailed email verification link points (`/verify-email?token=…`).
          { path: '/verify-email', element: <VerifyEmailPage /> },
          { path: '/invite/:token', element: <AcceptInvitePage /> },
          // Where the MCP endpoint's OAuth server asks a person to approve an agent client (a
          // Claude connector); the server sends the browser here, not to an API path.
          { path: '/oauth/consent', element: <OAuthConsentPage /> },
          { path: '/platform/login', element: <PlatformLoginPage /> },
        ],
      },
      // What has to be shot, for whoever holds the owner's link: no account, no shell.
      { path: '/cek/:token', element: <ShootPage /> },
      { path: '/plan/:token', element: <PlanPage /> },
      // A report, for whoever holds its link: no account, no shell.
      { path: '/rapor/:token', element: <ReportPage /> },
      // What a new business tells about itself, for whoever holds the form's link.
      { path: '/tanisma/:token', element: <IntakePage /> },
      {
        path: '/platform',
        element: <PlatformShell />,
        children: [
          { index: true, element: <Navigate to="/platform/workspaces" replace /> },
          { path: 'workspaces', element: <WorkspacesPage /> },
          { path: 'payments', element: <PaymentsPage /> },
          { path: 'health', element: <HealthPage /> },
        ],
      },
      {
        path: '/',
        element: <Shell />,
        children: [
          // Akış is the home page (owner request 2026-12-11); the old summary is Özet.
          // A workspace with no module yet is asked what it is for.
          { index: true, element: <StartOr><FlowPage /></StartOr> },
          { path: 'overview', element: <Navigate to="/" replace /> },
          { path: 'modules', element: <Navigate to="/showcase" replace /> },
          { path: 'modules/:moduleId', element: <ModuleDetailPage /> },
          // Modules other businesses offer, and the ones this workspace offers them.
          { path: 'showcase', element: <ShowcasePage /> },
          { path: 'showcase/:id', element: <ShowcaseModulePage /> },
          { path: 'flow', element: <Navigate to="/" replace /> },
          { path: 'activity', element: <LegacyRedirect to="/" /> },
          { path: 'billing', element: <BillingPage /> },
          { path: 'onboarding', element: <OnboardingPage /> },
          // Whoever writes to customers reads and answers what they write back (`gate::ANSWERING`),
          // so the conversations open with any of the three.
          { path: 'inbox', element: <InboxScreen /> },
          { path: 'inbox/setup', element: <ModuleGate moduleId={INBOX_MODULES} anyway><InboxSetup /></ModuleGate> },
          { path: 'inbox/numbers', element: <ModuleGate moduleId={INBOX_MODULES} anyway><InboxNumbers /></ModuleGate> },
          { path: 'inbox/:conversationId', element: <InboxScreen /> },
          { path: 'inbox/merges', element: <InboxMerges /> },
          // The Kişiler page is gone: people are found with the inbox's search. An old link lands there.
          { path: 'people', element: <Navigate to="/inbox" replace /> },
          { path: 'prospects/tasks', element: <ModuleGate moduleId="prospects"><ResearchTasksPage /></ModuleGate> },
          // One route for the list and a chosen prospect: the page keeps its filters between them.
          { path: 'prospects/:prospectId?', element: <ModuleGate moduleId="prospects"><ProspectsPage /></ModuleGate> },
          { path: 'outreach', element: <ModuleGate moduleId="outreach"><OutreachPage /></ModuleGate> },
          { path: 'outreach/templates', element: <ModuleGate moduleId="outreach"><OutreachTemplates /></ModuleGate> },
          { path: 'outreach/settings', element: <ModuleGate moduleId="outreach"><OutreachSettings /></ModuleGate> },
          // What every email to a person needs (sender details, the first-message permission for
          // businesses): email's, not the campaigns', so no module gate.
          { path: 'settings/email', element: <EmailSettingsPage /> },
          { path: 'outreach/new', element: <ModuleGate moduleId="outreach"><OutreachCampaign /></ModuleGate> },
          { path: 'outreach/:campaignId', element: <ModuleGate moduleId="outreach"><OutreachCampaign /></ModuleGate> },
          { path: 'calls', element: <ModuleGate moduleId="calls"><CallsPage /></ModuleGate> },
          { path: 'calls/:callId', element: <ModuleGate moduleId="calls"><CallDetail /></ModuleGate> },
          { path: 'designs/:key?', element: <ModuleGate moduleId="design"><DesignPage /></ModuleGate> },
          { path: 'sales', element: <ModuleGate moduleId="sales"><SalesPage /></ModuleGate> },
          { path: 'own-modules', element: <OwnModulesPage /> },
          { path: 'knowledge', element: <OwnTabs moduleId="strategy"><KnowledgePage /></OwnTabs> },
          // The strategy page became Bilgi bankası (design 2026-11-19 §4.11): every old address lands on it.
          { path: 'strategy', element: <Navigate to="/knowledge" replace /> },
          { path: 'capabilities', element: <CapabilitiesPage /> },
          { path: 'connect', element: <ConnectPage /> },
          // Where a provider sends the browser back after signing in (the OAuth redirect URI).
          { path: 'oauth/callback/:provider', element: <OAuthCallbackPage /> },
          { path: 'budget', element: <BudgetPage /> },
          // The old overview of every business: the menu switches between them.
          { path: 'customers', element: <Navigate to="/" replace /> },
          { path: 'team', element: <LegacyRedirect to="/users" /> },
          { path: 'team/distribution', element: <DistributionPage /> },
          { path: 'roles', element: <LegacyRedirect to="/users" /> },
          { path: 'api-keys', element: <LegacyRedirect to="/agents" /> },
          { path: 'agents', element: <AgentsPage /> },
          { path: 'ledger', element: <LegacyRedirect to="/" /> },
          { path: 'users', element: <UsersPage /> },
          { path: 'setup', element: <SetupPage /> },
          // Paylaşımlar (design 2026-11-19 §2): one page for the posts, the contents they are made
          // of and the library. It opens with any of the three modules (the library comes with
          // content, social and ads); the old pages' addresses land on it with their query mapped.
          { path: 'posts', element: <PostsRedirect /> },
          // Each module of the chain opens its own screen (owner request 2026-12-11): the studio's
          // production, the calendar's posting, the library.
          { path: 'content', element: <ModuleGate moduleId="content"><ModulePosts id="content" scope="content" /></ModuleGate> },
          { path: 'social', element: <ModuleGate moduleId="social"><ModulePosts id="social" scope="social" /></ModuleGate> },
          { path: 'ideas', element: <ModuleGate moduleId="ideas"><IdeasScreen /></ModuleGate> },
          { path: 'results', element: <ModuleGate moduleId="results"><ResultsScreen /></ModuleGate> },
          // The daily agent is a scheduled run that feeds the ideas, a source on the map: no screen.
          { path: 'daily', element: <Navigate to="/ideas" replace /> },
          // The comments had a module of their own until 30 Dec 2026.
          { path: 'replies/:conversationId?', element: <CommentsRedirect /> },
          { path: 'ads', element: <ModuleGate moduleId="ads"><AdsPage /></ModuleGate> },
          { path: 'materials', element: <ModuleGate moduleId="materials" instead={['content', 'social']}><ModulePosts id="materials" scope="materials" /></ModuleGate> },
          { path: 'studio', element: <LegacyRedirect page="studio" /> },
        ],
      },
      { path: '*', element: <NotFoundPage /> },
    ],
  },
];
