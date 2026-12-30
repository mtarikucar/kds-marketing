-- 0102_english_labels: Jeeta speaks English only, so the labels it wrote itself when it opened a
-- workspace become English: the system roles, the ready lost reasons, the ready knowledge cards'
-- titles, the general ad budget, the sale stages of the ready lists, the writing rules, the person's own
-- phone line and an erased person's name.
-- Only a label that is still exactly the one Jeeta wrote; a business's own words stay. Labels only:
-- no key, permission, card text or amount changes. Repeatable; the down gives the old ones back.
do $$ declare previous text; begin
    previous := current_setting('app.platform', true);
    perform set_config('app.platform', 'on', true);
    update roles r set name = d.new_label
        from (values
            ('owner', 'Sahip', 'Owner'),
            ('manager', 'Yönetici', 'Manager'),
            ('rep', 'Temsilci', 'Representative')
        ) as d (key, old_label, new_label)
        where r.is_system and r.key = d.key and r.name = d.old_label;
    update lost_reasons r set label = d.new_label
        from (values
            ('fiyat', 'Fiyat', 'Price'),
            ('zaman', 'Zaman', 'Timing'),
            ('rakip', 'Rakip', 'Competitor'),
            ('ulasilamadi', 'Ulaşılamadı', 'Unreachable'),
            ('ilgisiz', 'İlgisiz', 'Not interested'),
            ('diger', 'Diğer', 'Other')
        ) as d (key, old_label, new_label)
        where r.seeded and r.key = d.key and r.label = d.old_label;
    update knowledge_cards c set title = d.new_label
        from (values
            ('who_we_are', 'Biz kimiz', 'Who we are'),
            ('products_prices', 'Ürünler ve fiyat', 'Products and prices'),
            ('voice', 'Ses tonu', 'Voice'),
            ('customers', 'Müşterilerimiz', 'Our customers'),
            ('post_ideas', 'Paylaşım fikirleri', 'Post ideas'),
            ('who_we_seek', 'Kimi arıyoruz', 'Who we look for'),
            ('accounts_channels', 'Hesaplar ve kanallar', 'Accounts and channels'),
            ('references', 'Referanslar', 'References'),
            ('reply_standard', 'Standart iş ve fiyat', 'Standard work and price'),
            ('past_conversations', 'Önceki görüşmeler', 'Past conversations'),
            ('visual_style', 'Görsel stil', 'Visual style')
        ) as d (key, old_label, new_label)
        where c.key = d.key and c.title = d.old_label;
    update budget_items set name = 'Ad budget' where general and name = 'Reklam bütçesi';
    update board_records set title = 'Writing rules' where kind = 'writing' and title = 'Yazım kuralları';
    update capabilities set name = 'My own phone' where kind_key = 'own_phone' and name = 'Kendi telefonum';
    update people set display_name = 'deleted person' where display_name = 'silinmiş kişi';
    update sales_settings s set stages = named.stages
        from (
            select x.workspace_id, jsonb_agg(
                case when d.new_label is null then e.stage
                     else jsonb_set(e.stage, '{label}', to_jsonb(d.new_label::text)) end
                order by e.at) as stages
            from sales_settings x
            cross join lateral jsonb_array_elements(x.stages) with ordinality as e (stage, at)
            left join (values
            ('deposit', 'Kapora', 'Deposit'),
            ('proof', 'Önizleme onayı', 'Preview approval'),
            ('production', 'Üretim', 'Production'),
            ('shipping', 'Kargo', 'Shipping'),
            ('delivered', 'Teslim edildi', 'Delivered'),
            ('scheduled', 'Planlandı', 'Scheduled'),
            ('in_progress', 'Yapılıyor', 'In progress'),
            ('review', 'Müşteri onayı', 'Customer approval'),
            ('done', 'Tamamlandı', 'Done'),
            ('paid', 'Ödendi', 'Paid'),
            ('packed', 'Hazırlandı', 'Packed'),
            ('shipped', 'Kargoda', 'Shipped'),
            ('contract', 'Sözleşme onayı', 'Contract approval'),
            ('invoice', 'Fatura', 'Invoice'),
            ('delivery', 'Teslimat', 'Delivery'),
            ('paid', 'Tahsil edildi', 'Collected')
            ) as d (key, old_label, new_label)
                on d.key = e.stage ->> 'key' and d.old_label = e.stage ->> 'label'
            group by x.workspace_id
        ) named
        where s.workspace_id = named.workspace_id and s.stages <> named.stages;
    perform set_config('app.platform', coalesce(previous, ''), true);
end $$;
