//! Built-in browser for sessions without a usable Avahi service.
use super::*;
use futures_util::{stream::FuturesUnordered, StreamExt};
use mdns_sd::{Receiver, ScopedIp, ServiceDaemon, ServiceEvent};
use std::time::Duration;

struct Daemon(ServiceDaemon);

impl Drop for Daemon {
    fn drop(&mut self) {
        // Also runs on partial startup, cancellation and unwinding. The daemon owns all
        // five browsers. Bound the wait in case its worker has already failed.
        if let Ok(stopped) = self.0.shutdown() {
            let _ = stopped.recv_timeout(Duration::from_secs(1));
        }
    }
}

async fn receive(
    kind: &'static str,
    rx: Receiver<ServiceEvent>,
) -> Result<(&'static str, Receiver<ServiceEvent>, ServiceEvent), ()> {
    let event = rx.recv_async().await.map_err(|_| ())?;
    Ok((kind, rx, event))
}

fn instance(fullname: &str, kind: &str) -> Option<String> {
    let label = fullname.strip_suffix(&format!(".{kind}.local."))?;
    let mut name = String::new();
    let mut chars = label.chars();
    while let Some(c) = chars.next() {
        name.push(match c {
            '\\' => chars.next()?,
            '.' => return None,
            c => c,
        });
    }
    valid_instance(&name, kind).then_some(name)
}

fn address(ip: &ScopedIp) -> Option<(IpAddr, i32)> {
    let addr = ip.to_ip_addr();
    let index = match ip {
        ScopedIp::V6(v6) if link_local(*v6.addr()) => {
            let index = i32::try_from(v6.scope_id().index).ok()?;
            if index == 0 {
                return None;
            }
            index
        }
        _ => 0,
    };
    Some((addr, index))
}

fn resolved(kind: &str, info: &mdns_sd::ResolvedService) -> Option<Service> {
    let name = instance(info.get_fullname(), kind)?;
    // HashSet order is arbitrary. Prefer IPv4, then global IPv6, then scoped IPv6.
    let (ip, index) = info
        .get_addresses()
        .iter()
        .filter_map(address)
        .min_by_key(|(ip, index)| (*index != 0, *ip, *index))?;
    let txt = info
        .get_properties()
        .iter()
        .take(33)
        .map(|property| {
            let mut bytes = property.key().as_bytes().to_vec();
            if let Some(value) = property.val() {
                bytes.push(b'=');
                bytes.extend_from_slice(value);
            }
            bytes
        })
        .collect();
    service_from_fields(
        &name,
        kind,
        info.get_hostname(),
        &ip.to_string(),
        index,
        info.get_port(),
        txt,
    )
}

pub(super) async fn session(
    cache: &Mutex<Cache>,
    generation: u64,
    sink: &dyn EventSink,
) -> Result<(), ()> {
    let daemon = Daemon(ServiceDaemon::new().map_err(|_| ())?);
    let mut events = FuturesUnordered::new();
    for kind in SERVICE_TYPES {
        let rx = daemon.0.browse(&format!("{kind}.local.")).map_err(|_| ())?;
        events.push(receive(kind, rx));
    }
    let mut entries = BTreeMap::<String, Service>::new();
    let mut tick = tokio::time::interval(Duration::from_millis(300));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        tokio::select! {
            event = events.next() => {
                let (kind, rx, event) = event.ok_or(())??;
                events.push(receive(kind, rx));
                match event {
                    ServiceEvent::ServiceResolved(info) => {
                        let key = info.get_fullname();
                        entries.remove(key);
                        if entries.len() < MAX_SERVICES {
                            if let Some(service) = resolved(kind, &info) {
                                entries.insert(key.to_owned(), service);
                            }
                        }
                    }
                    ServiceEvent::ServiceRemoved(_, key) => { entries.remove(&key); }
                    ServiceEvent::SearchStopped(_) => return Err(()),
                    _ => {}
                }
            }
            _ = tick.tick() => publish(cache, generation, snapshot(entries.values()), sink),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn built_in_results_match_avahi_without_opening_sockets() {
        for kind in SERVICE_TYPES {
            let properties = [("path", "documents"), ("password", "private")];
            let info = mdns_sd::ServiceInfo::new(
                &format!("{kind}.local."),
                "Office NAS",
                "NAS.local.",
                "192.168.1.2",
                445,
                &properties[..],
            )
            .unwrap()
            .as_resolved_service();
            let avahi = parse_service((
                2,
                0,
                "Office NAS".into(),
                kind.into(),
                "local".into(),
                "NAS.local.".into(),
                0,
                "192.168.1.2".into(),
                445,
                vec![b"path=documents".to_vec()],
                0,
            ))
            .unwrap();
            assert_eq!(resolved(kind, &info), Some(avahi));
        }
    }

    #[test]
    fn only_accept_instances_of_the_requested_local_type() {
        assert_eq!(
            instance(r"Office\.NAS._smb._tcp.local.", SERVICE_TYPES[0]).as_deref(),
            Some("Office.NAS")
        );
        for value in [
            "._smb._tcp.local.",
            "NAS._nfs._tcp.local.",
            "NAS._smb._tcp.example.",
            "x.y._smb._tcp.local.",
        ] {
            assert!(instance(value, SERVICE_TYPES[0]).is_none());
        }
    }
}
