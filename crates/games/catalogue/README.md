# Built-in title catalogue

Schema 1 is `{"schema": 1, "titles": [...]}`. Each row supplies all `Title`
fields. Empty arrays and `{"kind": "none"}` are explicit; fields do not default.
`installation_target`, marker `root`, tool kinds and installer kinds are
snake-case tokens. Store, data-root and capability variants have a `kind` tag.
The files load in numeric prefix order, then in row order. Add a title using
existing capabilities by adding a row to the appropriate file.

The loader rejects unknown fields, tags and schema versions; invalid or
duplicate keys; blank display names; empty or duplicate stores and invalid Steam
IDs; invalid layout names and saves; and inconsistent capability declarations.
External launch, content-list plugins and config-file settings are the OpenMW
config route, not file-deploy capabilities. Config deployment and settings must
name the same file. INI settings need a `settings_directory`.

The registry owns the loaded descriptors. Keep the public Skyrim SE and OpenMW
`LAYOUT` constants as compatibility helpers, not registry inputs. The save-path
records are separate reviewed store/provenance data; Documents roots must match
them. Source archive formats are research evidence, not live reader capabilities
([P20 archive evidence](../../../docs/research/p20-bethesda-catalogue.md#p20c-capability-matrix)).
