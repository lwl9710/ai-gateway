// 本地 mock 上游，用于联调网关透传（非流式 + SSE 流式），无需真实 OpenAI。
import http from 'node:http'

const srv = http.createServer((req, res) => {
  let body = ''
  req.on('data', (c) => (body += c))
  req.on('end', () => {
    if (req.url === '/health') return res.end('ok')
    if (req.url === '/v1/models') {
      res.setHeader('content-type', 'application/json')
      return res.end(JSON.stringify({ object: 'list', data: [{ id: 'mock-model', object: 'model' }] }))
    }
    if (req.url === '/v1/chat/completions') {
      let stream = false
      try { stream = JSON.parse(body).stream === true } catch {}
      if (stream) {
        res.setHeader('content-type', 'text/event-stream')
        res.write('data: {"id":"x","object":"chat.completion.chunk","model":"mock-model","choices":[{"index":0,"delta":{"role":"assistant"},"finish_reason":null}]}\n\n')
        res.write('data: {"id":"x","object":"chat.completion.chunk","model":"mock-model","choices":[{"index":0,"delta":{"content":"Hello"},"finish_reason":null}]}\n\n')
        res.write('data: {"id":"x","object":"chat.completion.chunk","model":"mock-model","choices":[{"index":0,"delta":{"content":" world"},"finish_reason":null}]}\n\n')
        res.write('data: {"id":"x","object":"chat.completion.chunk","model":"mock-model","choices":[{"index":0,"delta":{},"finish_reason":"stop"}]}\n\n')
        res.write('data: {"id":"x","object":"chat.completion.chunk","model":"mock-model","choices":[],"usage":{"prompt_tokens":5,"completion_tokens":2,"total_tokens":7}}\n\n')
        res.write('data: [DONE]\n\n')
        return res.end()
      }
      res.setHeader('content-type', 'application/json')
      return res.end(
        JSON.stringify({
          id: 'chatcmpl-mock',
          object: 'chat.completion',
          choices: [{ index: 0, message: { role: 'assistant', content: 'Hello from mock upstream' }, finish_reason: 'stop' }],
          usage: { prompt_tokens: 5, completion_tokens: 4, total_tokens: 9 },
        }),
      )
    }
    res.statusCode = 404
    res.end('not found')
  })
})

srv.listen(9099, '127.0.0.1', () => console.log('mock upstream on http://127.0.0.1:9099'))
