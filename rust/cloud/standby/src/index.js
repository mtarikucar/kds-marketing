// Stands in front of Jeeta's public address only while the second machine serves; everything passes as it is.
export default {
  async fetch(request, env) {
    const url = new URL(request.url);
    url.hostname = env.SECOND_MACHINE;
    const answer = await fetch(new Request(url, request), { redirect: 'manual' });
    const marked = new Response(answer.body, answer);
    marked.headers.set('x-served-by', 'second-machine');
    return marked;
  },
};
