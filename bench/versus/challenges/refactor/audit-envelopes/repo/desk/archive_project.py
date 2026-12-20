"""Archive a project while keeping its name in history."""


def archive_project(projects, sink, actor, project_id):
    project = projects[project_id]
    if project['archived']:
        raise ValueError('already archived')
    project['archived'] = True
    sink.record(actor, 'project.archived', f'project:{project_id}', {'name': project['name']})
    return True
