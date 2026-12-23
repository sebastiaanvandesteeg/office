# The search hook of the office. The office runs this file for each web search of a local agent.
#
# In:  $env:SEARCH_QUERY has the words to search for.
# Out: JSON, a list of objects with a title, a url and a content. Plain text is also possible.
# Use "throw" for a problem. The agent then gets that text.
#
# This version uses Parallel, which needs no login for light use. The words go to
# search.parallel.ai, and Parallel can use them to train its models.
#
# You can change this file to use another service. The next search uses your version. Delete the
# file and open the office again to get the first version back.

$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'

$ask = @{
    jsonrpc = '2.0'
    id      = 1
    method  = 'tools/call'
    params  = @{
        name      = 'web_search'
        arguments = @{ objective = $env:SEARCH_QUERY; search_queries = @($env:SEARCH_QUERY) }
    }
} | ConvertTo-Json -Depth 5

$page = Invoke-WebRequest -UseBasicParsing -Method Post -Uri 'https://search.parallel.ai/mcp' `
    -UserAgent 'local-agent/1.0' -TimeoutSec 30 -ContentType 'application/json; charset=utf-8' `
    -Headers @{ Accept = 'application/json, text/event-stream' } `
    -Body ([Text.Encoding]::UTF8.GetBytes($ask))

# Windows PowerShell does not always read the answer as UTF-8.
$text = [Text.Encoding]::UTF8.GetString($page.RawContentStream.ToArray())
$answer = $text.Substring($text.IndexOf('{')) | ConvertFrom-Json
if ($answer.error) { throw $answer.error.message }
if ($answer.result.isError) { throw $answer.result.content[0].text }

$results = foreach ($found in $answer.result.structuredContent.results) {
    @{ title = $found.title; url = $found.url; content = $found.excerpts -join ' ' }
}
ConvertTo-Json -InputObject @($results)
