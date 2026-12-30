-- The old labels back, again only where the label is still exactly the one Jeeta writes. A workspace
-- opened in between gets the labels the release before would have given it. Repeatable.
do $$ declare previous text; begin
    previous := current_setting('app.platform', true);
    perform set_config('app.platform', 'on', true);
    update roles r set name = d.new_label
        from (values
            ('owner', 'Owner', 'Sahip'),
            ('manager', 'Manager', 'Yönetici'),
            ('rep', 'Representative', 'Temsilci')
        ) as d (key, old_label, new_label)
        where r.is_system and r.key = d.key and r.name = d.old_label;
    update lost_reasons r set label = d.new_label
        from (values
            ('fiyat', 'Price', 'Fiyat'),
            ('zaman', 'Timing', 'Zaman'),
            ('rakip', 'Competitor', 'Rakip'),
            ('ulasilamadi', 'Unreachable', 'Ulaşılamadı'),
            ('ilgisiz', 'Not interested', 'İlgisiz'),
            ('diger', 'Other', 'Diğer')
        ) as d (key, old_label, new_label)
        where r.seeded and r.key = d.key and r.label = d.old_label;
    update knowledge_cards c set title = d.new_label
        from (values
            ('who_we_are', 'Who we are', 'Biz kimiz'),
            ('products_prices', 'Products and prices', 'Ürünler ve fiyat'),
            ('voice', 'Voice', 'Ses tonu'),
            ('customers', 'Our customers', 'Müşterilerimiz'),
            ('post_ideas', 'Post ideas', 'Paylaşım fikirleri'),
            ('who_we_seek', 'Who we look for', 'Kimi arıyoruz'),
            ('accounts_channels', 'Accounts and channels', 'Hesaplar ve kanallar'),
            ('references', 'References', 'Referanslar'),
            ('reply_standard', 'Standard work and price', 'Standart iş ve fiyat'),
            ('past_conversations', 'Past conversations', 'Önceki görüşmeler'),
            ('visual_style', 'Visual style', 'Görsel stil')
        ) as d (key, old_label, new_label)
        where c.key = d.key and c.title = d.old_label;
    update budget_items set name = 'Reklam bütçesi' where general and name = 'Ad budget';
    update board_records set title = 'Yazım kuralları' where kind = 'writing' and title = 'Writing rules';
    update capabilities set name = 'Kendi telefonum' where kind_key = 'own_phone' and name = 'My own phone';
    update people set display_name = 'silinmiş kişi' where display_name = 'deleted person';
    update sales_settings s set stages = named.stages
        from (
            select x.workspace_id, jsonb_agg(
                case when d.new_label is null then e.stage
                     else jsonb_set(e.stage, '{label}', to_jsonb(d.new_label::text)) end
                order by e.at) as stages
            from sales_settings x
            cross join lateral jsonb_array_elements(x.stages) with ordinality as e (stage, at)
            left join (values
            ('deposit', 'Deposit', 'Kapora'),
            ('proof', 'Preview approval', 'Önizleme onayı'),
            ('production', 'Production', 'Üretim'),
            ('shipping', 'Shipping', 'Kargo'),
            ('delivered', 'Delivered', 'Teslim edildi'),
            ('scheduled', 'Scheduled', 'Planlandı'),
            ('in_progress', 'In progress', 'Yapılıyor'),
            ('review', 'Customer approval', 'Müşteri onayı'),
            ('done', 'Done', 'Tamamlandı'),
            ('paid', 'Paid', 'Ödendi'),
            ('packed', 'Packed', 'Hazırlandı'),
            ('shipped', 'Shipped', 'Kargoda'),
            ('contract', 'Contract approval', 'Sözleşme onayı'),
            ('invoice', 'Invoice', 'Fatura'),
            ('delivery', 'Delivery', 'Teslimat'),
            ('paid', 'Collected', 'Tahsil edildi')
            ) as d (key, old_label, new_label)
                on d.key = e.stage ->> 'key' and d.old_label = e.stage ->> 'label'
            group by x.workspace_id
        ) named
        where s.workspace_id = named.workspace_id and s.stages <> named.stages;
    perform set_config('app.platform', coalesce(previous, ''), true);
end $$;
