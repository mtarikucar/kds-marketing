// Reads out what a module from the store keeps, inside the same closed box: our code, their records.
const named = (name) => `"${name.replaceAll('"', '""')}"`;
/** How much text one page has at most, beside its first row. */
const MOST = 500000;
/** How many rows are held at once. */
const STEP = 20;

export default {
  title: "Records",
  functions: {
    page: {
      run(ctx, { from }) {
        const names = ctx.all("select name from sqlite_master where type='table' and substr(name,1,1)<>'_' and substr(name,1,7)<>'sqlite_' order by name");
        const tables = names.map(({ name }) => ({ name, rows: ctx.one(`select count(*) as n from ${named(name)}`).n }));
        if (!from) return { tables, rows: [], next: null };
        if (!tables.some((t) => t.name === from.table)) throw new Error(`No table ${from.table}: leave table out to read their names`);
        // Bytes do not come out of the box; their digits do.
        const [first] = ctx.all(`select * from ${named(from.table)} limit 1`);
        const columns = Object.keys(first ?? {}).map(named);
        const read = columns.map((c) => `case typeof(${c}) when 'blob' then hex(${c}) else ${c} end as ${c}`).join() || "*";
        const rows = [];
        let size = 0;
        while (rows.length < from.limit) {
          const some = ctx.all(`select ${read} from ${named(from.table)} limit ? offset ?`, STEP, from.after + rows.length);
          for (const row of some) {
            size += JSON.stringify(row).length;
            if (rows.length === from.limit || (rows.length > 0 && size > MOST)) return { tables, rows, next: from.after + rows.length };
            rows.push(row);
          }
          if (some.length < STEP) return { tables, rows, next: null };
        }
        return { tables, rows, next: from.after + rows.length };
      },
    },
  },
};
