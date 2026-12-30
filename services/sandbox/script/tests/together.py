# == every input has its outcome, in order
[[o.input['id'], o.state, o.output, o.error] for o in together(get_order, [{'id': 'O0001'}, {'id': 'none'}]) if o.state != 'done']
# => [["none", "failed", null, "get_order: there is no `none`"]]

# == an outcome is given back as data
together(tag_customer, [{'id': 'C1', 'tag': 'a'}])
# => [{"input": {"id": "C1", "tag": "a"}, "state": "done", "output": {"id": "C1"}, "error": null}]

# == no input asks for nothing
together(tag_customer, [])
# => []

# == any sequence of inputs
[o.output['id'] for o in together(tag_customer, ({'id': n, 'tag': 'a'} for n in ['a', 'b']))]
# => ["a", "b"]

# == only a tool is called
errors = []
for tool in (len, 'tag_customer', None, [], together):
    try:
        together(tool, [{}])
    except TypeError as error:
        errors.append(str(error))
[len(errors), set(errors)]
# => [5, ["together() takes one of your tools, and then a list of its inputs"]]

# == inputs over their limit are refused before any is called
try:
    together(tag_customer, [{'id': 'x' * 50_000}] * 11)
except ToolError as error:
    told = str(error)
[told, tag_customer('C1', 'a')]
# => ["tag_customer: its inputs together are over 512 KiB", {"id": "C1"}]
