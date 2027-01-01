import { networkInterfaces } from "node:os";
import mdns from "multicast-dns";

export const service = "_maclink._tcp.local";

export function addresses() {
  return Object.values(networkInterfaces()).flatMap(list =>
    (list ?? []).filter(nic => nic.family === "IPv4" && !nic.internal).map(nic => nic.address));
}

export function records(name: string, id: string, fp: string, port: number, ttl = 120) {
  const instance = name + "." + service;
  const target = "maclink-" + id + ".local";
  return [
    { name: service, type: "PTR" as const, ttl, data: instance },
    { name: instance, type: "SRV" as const, ttl, data: { port, target, priority: 0, weight: 0 } },
    { name: instance, type: "TXT" as const, ttl, data: [
      "proto=1", "name=" + name, "id=" + id, "fp=" + fp, "pair=required",
    ] },
    ...addresses().map(data => ({ name: target, type: "A" as const, ttl, data })),
  ];
}

export function advertise(name: string, id: string, fp: string, port: number, log: (line: string) => void) {
  const warn = (err: Error) => log("mDNS unavailable (" + err.message + "). Use manual IP:" + port);
  try {
    const dns = mdns();
    let ready = false;
    const announce = () => {
      const answers = records(name, id, fp, port);
      dns.respond(answers, err => { if (err) warn(err); });
    };
    dns.on("error", warn);
    dns.on("warning", warn);
    dns.on("ready", () => {
      ready = true;
      announce();
      log("Advertising " + name + "." + service);
    });
    dns.on("query", query => {
      const names = records(name, id, fp, port).map(record => record.name.toLowerCase());
      if (query.questions.some(q => names.includes(q.name.toLowerCase()))) announce();
    });
    return () => {
      if (ready) dns.respond(records(name, id, fp, port, 0), () => dns.destroy());
      else dns.destroy();
    };
  } catch (err) {
    warn(err as Error);
    return () => {};
  }
}
