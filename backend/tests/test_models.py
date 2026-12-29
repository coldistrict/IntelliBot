from sqlalchemy.orm import configure_mappers

from app.db.base import Base


def test_every_list_relationship_has_a_fixed_order():
    """Without one, PostgreSQL returns rows as they lie on disk, and a restore changes that."""
    configure_mappers()
    lists = {
        f"{mapper.class_.__name__}.{relationship.key}": relationship
        for mapper in Base.registry.mappers
        for relationship in mapper.relationships
        if relationship.uselist
    }
    unordered = [
        name
        for name, relationship in lists.items()
        if [str(column) for column in relationship.order_by or []]
        != [f"{relationship.mapper.local_table.name}.id"]
    ]

    assert lists
    assert unordered == []
