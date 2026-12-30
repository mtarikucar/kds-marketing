import { describe, expect, it } from 'vitest';
import { screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import en from '@/i18n/en.json';
import { delayed, mockFetch, renderAt, withStatus } from '@/test/render';
import { LOADED, leadsMe, outreachSettings, template } from '@/test/leads';

const english = template(2, { name: 'Hatırlatma', language: 'en', subject: 'Hello {{company}}', body: 'Hi {{first_name|there}}' });

function answers(extra: Record<string, unknown> = {}) {
  return {
    'GET /api/auth/me': leadsMe,
    'GET /api/outreach/settings': outreachSettings,
    'GET /api/outreach/templates': { items: [template(1), english], next: null },
    ...extra,
  };
}

async function openTemplate(name: string) {
  const user = userEvent.setup();
  const list = await screen.findByRole('list', { name: en.leads.templates.list }, LOADED);
  await user.click(within(list).getByRole('button', { name: new RegExp(name) }));
  return user;
}

describe('OutreachTemplates', () => {
  it('template_editor_renders_sample_and_footer', async () => {
    mockFetch(answers());
    renderAt('/outreach/templates');
    const user = await openTemplate('Tanışma 1');
    expect(screen.getByTestId('preview-subject')).toHaveTextContent('Merhaba Sample Cafe');
    const body = screen.getByTestId('preview-body');
    expect(body).toHaveTextContent('Merhaba Ayşe Yılmaz,');
    expect(body).toHaveTextContent('Sample Cafe için bir önerimiz var');
    const footer = screen.getByTestId('preview-footer');
    expect(footer).toHaveTextContent('Alfa Atölye · Örnek Mah. 1, İzmir');
    expect(footer).toHaveTextContent('Bu e-postayı işletmenizin herkese açık iletişim bilgileri üzerinden gönderiyoruz.');
    expect(footer).toHaveTextContent('Kişisel verilerin işlenmesi hakkında: https://alfa.example.invalid/kvkk');
    expect(footer).toHaveTextContent('Bu e-postaları almak istemiyorsanız:');
    expect(within(screen.getByRole('list', { name: en.leads.templates.links })).getByText('https://teklif.example.invalid/kafe')).toBeInTheDocument();

    // The source line follows the recipient's basis.
    await user.selectOptions(screen.getByRole('combobox', { name: en.leads.templates.recipient }), 'consent');
    expect(footer).toHaveTextContent('Bu e-postayı bizden ileti almayı kabul ettiğiniz için alıyorsunuz.');

    // A variable chip goes into the body and the preview fills it.
    await user.click(within(screen.getByRole('group', { name: en.leads.templates.vars })).getByRole('button', { name: '{{city}}' }));
    expect(screen.getByRole('textbox', { name: en.leads.templates.body })).toHaveValue(`${template(1).template.body}{{city}}`);
    expect(screen.getByTestId('preview-body').textContent?.endsWith('İzmir')).toBe(true);

    // The footer is in the template's language.
    await openTemplate('Hatırlatma');
    expect(screen.getByTestId('preview-footer')).toHaveTextContent('To stop receiving these emails:');
    expect(screen.getByTestId('preview-body')).toHaveTextContent('Hi Ayşe');
  });

  it('unknown_variable_error_shown', async () => {
    const calls = mockFetch(
      answers({
        'POST /api/outreach/templates': withStatus(422, {
          code: 'VALIDATION',
          message: 'unknown variable',
          details: { field: 'body', reason: 'unknown_variable', name: 'custom.teklif' },
        }),
      }),
    );
    renderAt('/outreach/templates');
    const user = userEvent.setup();
    await user.click(await screen.findByRole('button', { name: en.leads.templates.new }, LOADED));
    const form = within(screen.getByRole('form', { name: en.leads.templates.editor }));
    await user.type(form.getByRole('textbox', { name: en.leads.templates.name }), 'New');
    await user.click(form.getByRole('textbox', { name: en.leads.templates.subject }));
    await user.paste('Merhaba {{firma}}');
    await user.click(form.getByRole('textbox', { name: en.leads.templates.body }));
    await user.paste('Selam {{custom.teklif}}');
    expect(await form.findByText('Unknown variable in the Subject: firma')).toBeInTheDocument();
    const save = form.getByRole('button', { name: en.leads.templates.create });
    expect(save).toBeDisabled();
    // Fixed here, the server may still name one it refuses.
    await user.clear(form.getByRole('textbox', { name: en.leads.templates.subject }));
    await user.type(form.getByRole('textbox', { name: en.leads.templates.subject }), 'Merhaba');
    expect(form.queryByText('Unknown variable in the Subject: firma')).not.toBeInTheDocument();
    await user.click(save);
    expect(await form.findByText('Unknown variable in the Body: custom.teklif')).toBeInTheDocument();
    expect(calls.find((c) => c.method === 'POST')?.body).toMatchObject({
      name: 'New',
      language: 'tr',
      subject: 'Merhaba',
      body: 'Selam {{custom.teklif}}',
    });
  });

  it('template_editor_resets_on_template_change', async () => {
    mockFetch(answers());
    renderAt('/outreach/templates');
    const user = await openTemplate('Tanışma 1');
    const name = screen.getByRole('textbox', { name: en.leads.templates.name });
    await user.clear(name);
    await user.type(name, 'Taslak ad');
    await openTemplate('Hatırlatma');
    // What was typed is asked about first; leaving it brings the other template's own words.
    await user.click(await screen.findByRole('button', { name: en.kit.discard.drop }));
    expect(screen.getByRole('textbox', { name: en.leads.templates.name })).toHaveValue('Hatırlatma');
    expect(screen.getByRole('textbox', { name: en.leads.templates.subject })).toHaveValue('Hello {{company}}');
  });

  it('a_new_template_is_saved_once_with_its_request_key', async () => {
    const calls = mockFetch(answers({ 'POST /api/outreach/templates': delayed(300, template(3)) }));
    renderAt('/outreach/templates');
    const user = userEvent.setup();
    await user.click(await screen.findByRole('button', { name: en.leads.templates.new }, LOADED));
    const formEl = screen.getByRole('form', { name: en.leads.templates.editor });
    const form = within(formEl);
    await user.type(form.getByRole('textbox', { name: en.leads.templates.name }), 'New');
    await user.type(form.getByRole('textbox', { name: en.leads.templates.subject }), 'Merhaba');
    await user.type(form.getByRole('textbox', { name: en.leads.templates.body }), 'Selam');
    (formEl as HTMLFormElement).requestSubmit();
    (formEl as HTMLFormElement).requestSubmit();
    await waitFor(() => expect(calls.filter((c) => c.method === 'POST')).toHaveLength(1));
    expect(typeof (calls.find((c) => c.method === 'POST')!.body as { request_key: unknown }).request_key).toBe('string');
  });
});
