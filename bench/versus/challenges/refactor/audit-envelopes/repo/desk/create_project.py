"""Create an active project under a unique ID."""


def create_project(projects, sink, actor, project_id, name):
    if project_id in projects or not name.strip():
        raise ValueError('invalid project')
    projects[project_id] = {'name': name, 'archived': False}
    sink.record(actor, 'project.created', f'project:{project_id}', {'name': name})
    return project_id
