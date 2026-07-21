# sshseed

`sshseed` turns a new SSH login into a named host you can use every day.

```console
$ sshseed production root@203.0.113.10
$ ssh production
```

It creates a dedicated key, installs the public half on the server, adds the
host to your SSH config, and checks that the new login works.

## Status

The command-line interface is in place. The SSH setup workflow is being built
in the next commits.

## Usage

```text
sshseed [OPTIONS] <alias> <user@host>
```

Use `--port` (or `-p`) when the server does not listen on port 22.

## License

MIT
